// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The page of the rules that keep Downloads tidy (`tidy.rs`): the rules, what they would move
//! right now, and what they moved, each with a way back. Opening it is in
//! `workspace/tool_pages.rs`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use arke_core::Entry;
use arke_core::dirsize::Category;
use arke_core::entry::EntryKind;
use arke_core::format::{format_count, format_size};
use arke_core::tidy::{Move, Rule, What, endings, plan, without_rule};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, Render,
    ScrollHandle, SharedString, Subscription, Window, div, prelude::*, svg,
};

use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::components::{Button, ButtonVariant, IconButton, Switch, field};
use crate::explorer::{Services, entry_icon};
use crate::keynav::KeyStop as _;
use crate::properties::category_name;
use crate::shell::PickRequest;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use crate::tidy::{Moved, TidyStore, listed};

/// The rows shown at most of what would move, and of what did.
const SHOWN: usize = 60;
/// The files a rule names as examples, and the endings without a rule that are offered.
const EXAMPLES: usize = 3;
const OFFERED: usize = 14;

/// What the page asks of the window.
pub(crate) enum TidyPageEvent {
    Close,
    /// Show this item selected in its folder, in a tab.
    Show(PathBuf),
}

/// The text boxes of a rule.
struct Fields {
    exts: Entity<TextInput>,
    words: Entity<TextInput>,
    days: Entity<TextInput>,
    /// The name and the age are shown too.
    more: bool,
    _typed: [Subscription; 3],
}

pub(crate) struct TidyPage {
    services: Services,
    store: Entity<TidyStore>,
    folder: PathBuf,
    /// The folder's files; `None` until they were read.
    entries: Option<Vec<Entry>>,
    moves: Vec<Move>,
    /// The endings no rule is for, with how many files have each.
    loose: Vec<(String, usize)>,
    /// The one of them the user is asked the folder of.
    asked: Option<String>,
    /// One for each rule.
    fields: Vec<Fields>,
    /// The files moved when the folder was read last.
    seen: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _store: Subscription,
}

impl EventEmitter<TidyPageEvent> for TidyPage {}

impl Focusable for TidyPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The rules offered to begin with: each kind in a folder of its own, in `folder`.
fn suggested(folder: &Path) -> Vec<Rule> {
    What::ALL
        .into_iter()
        .filter(|what| *what != What::Any)
        .map(|what| Rule {
            on: true,
            kinds: vec![what],
            to: folder.join(what_name(what)),
            ..Rule::default()
        })
        .collect()
}

fn what_name(what: What) -> String {
    match what {
        What::Any => t!("tidy.any").into_owned(),
        What::Images => category_name(Category::Images),
        What::Video => category_name(Category::Video),
        What::Audio => category_name(Category::Audio),
        What::Documents => category_name(Category::Documents),
        What::Archives => category_name(Category::Archives),
        What::Programs => t!("tidy.programs").into_owned(),
    }
}

/// Endings as the user writes them.
fn written(exts: &[String]) -> String {
    let exts: Vec<String> = exts.iter().map(|ext| format!(".{ext}")).collect();
    exts.join(", ")
}

/// A choice that is on or off, or a thing to pick.
fn chip(id: String, label: String, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .a11y_button(SharedString::from(label.clone()))
        .key_stop()
        .h(theme::h_ctl_sm())
        .px(theme::s_12())
        .flex()
        .items_center()
        .rounded(theme::R_FULL)
        .border_1()
        .border_color(if on {
            theme::signal_line()
        } else {
            theme::line()
        })
        .bg(if on {
            theme::signal_wash()
        } else {
            theme::wash()
        })
        .hover(|s| s.border_color(theme::signal_line()))
        .cursor_pointer()
        .text_size(theme::fs_12())
        .text_color(if on {
            theme::text()
        } else {
            theme::text_muted()
        })
        .whitespace_nowrap()
        .child(label)
}

fn small(text: String) -> gpui::Div {
    div()
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(text)
}

fn heading(text: String) -> gpui::Div {
    div()
        .pt(theme::s_12())
        .text_size(theme::fs_13())
        .font_weight(theme::FW_STRONG)
        .child(text)
}

fn arrow() -> impl IntoElement {
    svg()
        .path(Icon::ArrowRight.path())
        .flex_none()
        .size(theme::icon_sm())
        .text_color(theme::text_subtle())
}

impl TidyPage {
    pub(crate) fn new(services: Services, folder: PathBuf, cx: &mut Context<Self>) -> Self {
        let store = TidyStore::global(cx);
        store.update(cx, |store, cx| {
            store.serve(&services);
            store.keep_tidy(&folder, cx);
        });
        let watched = cx.observe(&store, |this, store, cx| {
            let state = store.read(cx).state();
            let (rules, moved) = (state.rules.len(), state.moved.len());
            if rules != this.fields.len() {
                this.make_fields(cx);
            }
            if moved == this.seen {
                this.plan(cx);
            } else {
                this.look(cx);
            }
        });
        let mut page = Self {
            services,
            store,
            folder,
            entries: None,
            moves: Vec::new(),
            loose: Vec::new(),
            asked: None,
            fields: Vec::new(),
            seen: 0,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _store: watched,
        };
        page.make_fields(cx);
        page.look(cx);
        page
    }

    /// Reads the folder again.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.seen = self.store.read(cx).state().moved.len();
        let (services, folder) = (self.services.clone(), self.folder.clone());
        let entries = crate::ask::on_thread("tidy-look", move || listed(&services, &folder));
        cx.spawn(async move |this, cx| {
            let entries = entries.await.unwrap_or_default();
            let _ = this.update(cx, |page, cx| {
                page.entries = Some(entries);
                page.plan(cx);
            });
        })
        .detach();
    }

    /// What the rules would move right now.
    fn plan(&mut self, cx: &mut Context<Self>) {
        let rules = &self.store.read(cx).state().rules;
        let entries = self.entries.as_deref().unwrap_or_default();
        self.moves = plan(&self.folder, entries, rules, SystemTime::now());
        self.loose = without_rule(entries, rules, SystemTime::now());
        let loose = &self.loose;
        self.asked
            .take_if(|asked| !loose.iter().any(|(ext, _)| ext == asked));
        cx.notify();
    }

    fn make_fields(&mut self, cx: &mut Context<Self>) {
        let rules = self.store.read(cx).state().rules.clone();
        self.fields = rules
            .into_iter()
            .enumerate()
            .map(|(ix, rule)| {
                let more = !rule.words.is_empty() || rule.days > 0;
                let exts = cx.new(|cx| {
                    let mut input = TextInput::new(t!("tidy.exts_hint"), cx).key_stop();
                    input.set_text(written(&rule.exts), cx);
                    input
                });
                let words = cx.new(|cx| {
                    let mut input = TextInput::new(t!("tidy.words_hint"), cx).key_stop();
                    input.set_text(rule.words, cx);
                    input
                });
                let days = cx.new(|cx| {
                    let mut input = TextInput::new("0", cx).key_stop();
                    input.set_max_len(4);
                    if rule.days > 0 {
                        input.set_text(rule.days.to_string(), cx);
                    }
                    input
                });
                let typed = [
                    cx.subscribe(&exts, move |this, input, event: &InputEvent, cx| {
                        let exts = endings(input.read(cx).text());
                        this.typed(ix, event, move |rule| rule.exts = exts, cx);
                    }),
                    cx.subscribe(&words, move |this, input, event: &InputEvent, cx| {
                        let text = input.read(cx).text().to_owned();
                        this.typed(ix, event, move |rule| rule.words = text, cx);
                    }),
                    cx.subscribe(&days, move |this, input, event: &InputEvent, cx| {
                        let days = input.read(cx).text().trim().parse().unwrap_or(0);
                        this.typed(ix, event, move |rule| rule.days = days, cx);
                    }),
                ];
                Fields {
                    exts,
                    words,
                    days,
                    more,
                    _typed: typed,
                }
            })
            .collect();
    }

    fn typed(
        &self,
        ix: usize,
        event: &InputEvent,
        set: impl FnOnce(&mut Rule),
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => self.set(ix, set, cx),
            InputEvent::Cancel => cx.emit(TidyPageEvent::Close),
            InputEvent::Confirm => {}
        }
    }

    fn set(&self, ix: usize, set: impl FnOnce(&mut Rule), cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            store.change(
                |state| {
                    if let Some(rule) = state.rules.get_mut(ix) {
                        set(rule);
                    }
                },
                cx,
            );
        });
    }

    /// Changes the list of rules itself: their boxes are made anew.
    fn set_rules(&mut self, change: impl FnOnce(&mut Vec<Rule>), cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            store.change(|state| change(&mut state.rules), cx);
        });
        self.make_fields(cx);
        self.plan(cx);
    }

    fn pick_folder(&self, ix: usize, window: &Window, cx: &Context<Self>) {
        let rules = &self.store.read(cx).state().rules;
        let now = rules.get(ix).map(|rule| rule.to.clone());
        let request = PickRequest {
            folders: true,
            title: t!("tidy.to").into_owned(),
            filter_name: String::new(),
            patterns: String::new(),
            folder: now.filter(|to| !to.as_os_str().is_empty()),
        };
        let picked = move |this: &mut Self, path: PathBuf, cx: &mut Context<Self>| {
            this.set(ix, move |rule| rule.to = path, cx);
        };
        crate::pick_file::pick_file(&self.services.shell, request, window, cx, picked);
    }

    /// A new rule for the ending `ext`, once its folder was picked.
    fn pick_folder_for(&self, ext: String, window: &Window, cx: &Context<Self>) {
        let request = PickRequest {
            folders: true,
            title: t!("tidy.to").into_owned(),
            filter_name: String::new(),
            patterns: String::new(),
            folder: Some(self.folder.clone()),
        };
        let picked = move |this: &mut Self, path: PathBuf, cx: &mut Context<Self>| {
            this.asked = None;
            let rule = Rule {
                on: true,
                exts: vec![ext],
                to: path,
                ..Rule::default()
            };
            this.set_rules(|rules| rules.push(rule), cx);
        };
        crate::pick_file::pick_file(&self.services.shell, request, window, cx, picked);
    }

    /// The endings no rule is for: picking one asks where its files go.
    fn render_loose(&self, rules: &[Rule], cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.loose.is_empty() {
            return None;
        }
        let chips: Vec<_> = self
            .loose
            .iter()
            .take(OFFERED)
            .map(|(ext, count)| {
                let on = self.asked.as_ref() == Some(ext);
                let picked = ext.clone();
                let label = format!(".{ext}  {}", format_count(*count));
                chip(format!("tidy-loose-{ext}"), label, on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        this.asked = (!on).then(|| picked.clone());
                        cx.notify();
                    },
                ))
            })
            .collect();
        let asked = self.asked.clone().map(|ext| {
            let to: Vec<_> = rules
                .iter()
                .enumerate()
                .filter(|(_, rule)| !rule.to.as_os_str().is_empty())
                .map(|(ix, rule)| {
                    let ext = ext.clone();
                    Button::new(("tidy-give", ix), arke_core::path::shown_name(&rule.to))
                        .icon(Icon::Folder)
                        .key_stop()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.asked = None;
                            let ext = ext.clone();
                            this.set_rules(
                                |rules| {
                                    if let Some(rule) = rules.get_mut(ix) {
                                        rule.on = true;
                                        rule.exts.push(ext);
                                    }
                                },
                                cx,
                            );
                        }))
                })
                .collect();
            let other = ext.clone();
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_8())
                .pt(theme::s_4())
                .child(small(t!("tidy.where", ext = ext).into_owned()))
                .children(to)
                .child(
                    Button::new("tidy-give-other", t!("tidy.other_folder").into_owned())
                        .icon(Icon::FolderPlus)
                        .variant(ButtonVariant::Subtle)
                        .key_stop()
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.pick_folder_for(other.clone(), window, cx);
                        })),
                )
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_8())
                .py(theme::s_8())
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .font_weight(theme::FW_STRONG)
                        .child(t!("tidy.loose").into_owned()),
                )
                .child(small(t!("tidy.loose_note").into_owned()))
                .child(div().flex().flex_wrap().gap(theme::s_6()).children(chips))
                .children(asked)
                .into_any_element(),
        )
    }

    /// Which files a rule would move now, or why none.
    fn examples(&self, ix: usize, rule: &Rule) -> String {
        if rule.to.as_os_str().is_empty() {
            return t!("tidy.no_folder").into_owned();
        }
        if !rule.says_which() {
            return t!("tidy.no_files_said").into_owned();
        }
        let mine: Vec<&Move> = self.moves.iter().filter(|one| one.rule == ix).collect();
        if mine.is_empty() {
            return t!("tidy.no_match").into_owned();
        }
        let names: Vec<String> = mine
            .iter()
            .take(EXAMPLES)
            .map(|one| arke_core::path::shown_name(&one.from))
            .collect();
        let count = format_count(mine.len());
        t!("tidy.matches", count = count, names = names.join(", ")).into_owned()
    }

    /// The folder as the user knows it: from this one on when it is in it.
    fn place(&self, path: &Path) -> String {
        match path.strip_prefix(&self.folder) {
            Ok(rest) if !rest.as_os_str().is_empty() => {
                let own = arke_core::path::shown_name(&self.folder);
                format!("{own} › {}", rest.display())
            }
            _ => path.display().to_string(),
        }
    }

    #[expect(clippy::too_many_lines, reason = "one card, top to bottom")]
    fn render_rule(
        &self,
        ix: usize,
        rule: &Rule,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let fields = self.fields.get(ix)?;
        let weak = cx.entity().downgrade();
        let kinds: Vec<_> = What::ALL
            .into_iter()
            .enumerate()
            .map(|(kind, what)| {
                let on = rule.kinds.contains(&what);
                let id = format!("tidy-what-{ix}-{kind}");
                chip(id, what_name(what), on)
                    .aria_toggled(crate::a11y::toggled(on))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set(
                            ix,
                            |rule| {
                                if on {
                                    rule.kinds.retain(|kind| *kind != what);
                                } else {
                                    rule.kinds.push(what);
                                }
                            },
                            cx,
                        );
                    }))
            })
            .collect();
        let to = if rule.to.as_os_str().is_empty() {
            t!("tidy.choose").into_owned()
        } else {
            self.place(&rule.to)
        };
        let title = t!("tidy.rule", number = ix + 1).into_owned();
        let more = fields.more;
        let line = || {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_8())
                .when(!rule.on, |d| d.opacity(0.6))
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_12())
                .p(theme::s_16())
                .rounded(theme::r_12())
                .border_1()
                .border_color(theme::line())
                .bg(theme::wash())
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(theme::s_12())
                        .child(
                            Switch::new(("tidy-on", ix), rule.on)
                                .label(title)
                                .key_stop()
                                .on_toggle(move |on, _, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.set(ix, |rule| rule.on = on, cx);
                                    });
                                }),
                        )
                        .child(small(t!("tidy.goes_to").into_owned()))
                        .child(
                            Button::new(("tidy-to", ix), to)
                                .icon(Icon::Folder)
                                .key_stop()
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.pick_folder(ix, window, cx);
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new(("tidy-more", ix), t!("tidy.more_options").into_owned())
                                .variant(ButtonVariant::Quiet)
                                .key_stop()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if let Some(fields) = this.fields.get_mut(ix) {
                                        fields.more = !more;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            IconButton::new(
                                ("tidy-remove", ix),
                                Icon::Trash,
                                t!("tidy.remove").into_owned(),
                            )
                            .quiet()
                            .key_stop()
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    this.set_rules(
                                        |rules| {
                                            if ix < rules.len() {
                                                rules.remove(ix);
                                            }
                                        },
                                        cx,
                                    );
                                },
                            )),
                        ),
                )
                .child(
                    line()
                        .child(small(t!("tidy.kinds").into_owned()))
                        .children(kinds),
                )
                .child(
                    line().child(small(t!("tidy.exts").into_owned())).child(
                        field(&fields.exts, window, cx)
                            .debug_selector(move || format!("tidy-exts-{ix}"))
                            .flex_grow(1.)
                            .w(theme::width_for_text(240.)),
                    ),
                )
                .when(more, |d| {
                    d.child(
                        line()
                            .child(small(t!("tidy.words").into_owned()))
                            .child(
                                field(&fields.words, window, cx)
                                    .flex_grow(1.)
                                    .w(theme::width_for_text(170.)),
                            )
                            .child(small(t!("tidy.days").into_owned()))
                            .child(field(&fields.days, window, cx).w(theme::width_for_text(56.))),
                    )
                })
                .child(small(self.examples(ix, rule)))
                .into_any_element(),
        )
    }

    /// A file and where it goes or went, with what can be done about it.
    fn file_row(
        id: (&'static str, usize),
        path: &Path,
        to: String,
        end: Option<AnyElement>,
    ) -> AnyElement {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let icon = entry_icon(
            &Entry::new(&*name, EntryKind::File, 0, None, 0),
            theme::icon(),
        );
        let label = crate::a11y::item_label(&name, &[SharedString::from(to.clone())]);
        div()
            .id(id)
            .debug_selector(move || format!("{}-{}", id.0, id.1))
            .a11y_row_text(label.into())
            .min_h(theme::h_ctl())
            .w_full()
            .px(theme::s_12())
            .flex()
            .items_center()
            .gap(theme::s_12())
            .text_size(theme::fs_13())
            .child(icon)
            .child(div().flex_1().min_w_0().truncate().child(name.into_owned()))
            .child(arrow())
            .child(small(to).flex_1().min_w_0().truncate())
            .children(end)
            .into_any_element()
    }

    fn render_moves(&self, running: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = self.moves.len();
        let bytes: u64 = self.moves.iter().map(|one| one.bytes).sum();
        let text = match (&self.entries, count) {
            (None, _) => t!("space.looking"),
            (_, 0) => t!("tidy.nothing"),
            _ => t!(
                "tidy.would_move",
                count = format_count(count),
                size = format_size(bytes)
            ),
        }
        .into_owned();
        let bar = div()
            .flex()
            .items_center()
            .gap(theme::s_12())
            .pt(theme::s_12())
            .child(
                div()
                    .id("tidy-status")
                    .a11y_live(gpui::Role::Status, text.clone())
                    .flex_1()
                    .min_w_0()
                    .text_size(theme::fs_13())
                    .font_weight(theme::FW_STRONG)
                    .child(text),
            )
            .child(
                Button::new("tidy-look", t!("space.again").into_owned())
                    .icon(Icon::Refresh)
                    .variant(ButtonVariant::Quiet)
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.look(cx))),
            )
            .child(
                Button::new("tidy-run", t!("tidy.run").into_owned())
                    .variant(ButtonVariant::Primary)
                    .disabled(count == 0 || running)
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let moves = this.moves.clone();
                        this.store.update(cx, |store, cx| store.run_now(moves, cx));
                    })),
            )
            .into_any_element();
        let rows = self.moves.iter().take(SHOWN).enumerate().map(|(ix, one)| {
            Self::file_row(("tidy-move", ix), &one.from, self.place(&one.to), None)
        });
        let more = (count > SHOWN).then(|| {
            small(t!("tidy.more", count = format_count(count - SHOWN)).into_owned())
                .px(theme::s_12())
                .into_any_element()
        });
        std::iter::once(bar).chain(rows).chain(more).collect()
    }

    fn render_moved(&self, moved: &[Moved], cx: &mut Context<Self>) -> Vec<AnyElement> {
        if moved.is_empty() {
            return Vec::new();
        }
        let title = heading(t!("tidy.moved").into_owned()).into_any_element();
        let rows = moved.iter().take(SHOWN).enumerate().map(|(ix, one)| {
            let when = SystemTime::UNIX_EPOCH + Duration::from_secs(one.at);
            let when = self.services.shell.format_time_short(when);
            let to = one.to.parent().unwrap_or(&one.to);
            let (back, show) = (one.clone(), one.to.clone());
            let end = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(theme::s_4())
                .child(small(when))
                .child(
                    IconButton::new(
                        ("tidy-show", ix),
                        Icon::Folder,
                        t!("menu.open_file_location").into_owned(),
                    )
                    .quiet()
                    .key_stop()
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(TidyPageEvent::Show(show.clone()));
                    })),
                )
                .child(
                    Button::new(("tidy-back", ix), t!("tidy.put_back").into_owned())
                        .variant(ButtonVariant::Subtle)
                        .key_stop()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let back = back.clone();
                            this.store.update(cx, |store, cx| store.put_back(back, cx));
                        })),
                )
                .into_any_element();
            Self::file_row(("tidy-moved", ix), &one.to, self.place(to), Some(end))
        });
        std::iter::once(title).chain(rows).collect()
    }

    /// The button that adds a rule, with ones to begin with while there are none.
    fn render_add(none: bool, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .gap(theme::s_8())
            .when(none, |d| {
                d.child(
                    Button::new("tidy-suggest", t!("tidy.suggest").into_owned())
                        .variant(ButtonVariant::Primary)
                        .key_stop()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            let rules = suggested(&this.folder);
                            this.set_rules(|all| *all = rules, cx);
                        })),
                )
            })
            .child(
                Button::new("tidy-add", t!("tidy.add").into_owned())
                    .icon(Icon::Plus)
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.set_rules(
                            |rules| {
                                rules.push(Rule {
                                    on: true,
                                    ..Rule::default()
                                });
                            },
                            cx,
                        );
                    })),
            )
    }

    fn render_auto(&self, auto: bool) -> AnyElement {
        let store = self.store.clone();
        div()
            .flex()
            .items_center()
            .gap(theme::s_12())
            .p(theme::s_16())
            .rounded(theme::r_12())
            .border_1()
            .border_color(if auto {
                theme::signal_line()
            } else {
                theme::line()
            })
            .when(auto, |d| d.bg(theme::signal_tint()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .child(
                        div()
                            .font_weight(theme::FW_STRONG)
                            .child(t!("tidy.auto").into_owned()),
                    )
                    .child(small(t!("tidy.auto_note").into_owned())),
            )
            .child(
                Switch::new("tidy-auto", auto)
                    .label(t!("tidy.auto").into_owned())
                    .key_stop()
                    .on_toggle(move |on, _, cx| {
                        store.update(cx, |store, cx| {
                            store.change(|state| state.auto = on, cx);
                        });
                    }),
            )
            .into_any_element()
    }
}

impl Render for TidyPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        crate::keynav::set_view(Some(self.scroll.clone()));
        let store = self.store.read(cx);
        let (state, running) = (store.state().clone(), store.is_running());
        let rules: Vec<_> = state
            .rules
            .iter()
            .enumerate()
            .filter_map(|(ix, rule)| self.render_rule(ix, rule, window, cx))
            .collect();
        let title = t!("tidy.title").into_owned();
        let add = Self::render_add(state.rules.is_empty(), cx);
        let loose = self.render_loose(&state.rules, cx);
        let column = div()
            .w_full()
            .max_w(theme::width_for_text(860.))
            .flex()
            .flex_col()
            .gap(theme::s_8())
            .child(
                div()
                    .id("tidy-title")
                    .a11y(gpui::Role::Heading, title.clone())
                    .aria_level(1)
                    .map(theme::type_page_title)
                    .child(title),
            )
            .child(small(t!("tidy.intro").into_owned()))
            .child(small(self.folder.display().to_string()).pb(theme::s_8()))
            .when(!state.rules.is_empty(), |d| {
                d.child(self.render_auto(state.auto)).children(loose)
            })
            .children(rules)
            .child(add)
            .when(!state.rules.is_empty(), |d| {
                d.children(self.render_moves(running, cx))
            })
            .children(self.render_moved(&state.moved, cx));
        div()
            .id("tidy")
            .a11y(gpui::Role::Group, t!("tidy.title"))
            .key_context("TidyPage")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(|_, e: &gpui::KeyDownEvent, window, cx| {
                let m = &e.keystroke.modifiers;
                match e.keystroke.key.as_str() {
                    "escape" => cx.emit(TidyPageEvent::Close),
                    "tab" if !(m.control || m.alt || m.platform) => {
                        if m.shift {
                            crate::keynav::prev(window, cx);
                        } else {
                            crate::keynav::next(window, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .id("tidy-scroll")
                    .debug_selector(|| "tidy-scroll".to_owned())
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .w_full()
                            .p(theme::s_32())
                            .flex()
                            .justify_center()
                            .child(column),
                    ),
            )
    }
}
