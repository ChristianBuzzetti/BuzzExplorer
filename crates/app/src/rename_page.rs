// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The page that renames many items by rules ([`arke_core::rename_rules`]): the rules on top, and
//! under them what each item is called and would be called, as it is typed. Nothing is renamed
//! until its button is pressed, and then as one operation with one undo. Opening it and running
//! that are in `workspace/tool_pages.rs`.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use arke_core::entry::{Entry, EntryKind};
use arke_core::format::format_count;
use arke_core::rename_rules::{Case, Item, Number, Planned, Problem, Rules};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, Render,
    ScrollHandle, SharedString, Subscription, UniformListScrollHandle, Window, div, prelude::*,
    svg,
};

use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::components::{Button, ButtonVariant, Segmented, Switch, field, segment};
use crate::explorer::{Services, entry_icon, item_list, scrolled};
use crate::keynav::KeyStop as _;
use crate::scrollbar::ScrollbarDrag;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// What the page asks of the window.
pub(crate) enum RenamePageEvent {
    Close,
    /// Give each of these its new name.
    Rename(Vec<(PathBuf, String)>),
}

pub(crate) struct RenamePage {
    items: Vec<Item>,
    /// The names in the folders of the items; `None` until they were read.
    taken: Option<HashMap<PathBuf, HashSet<String>>>,
    rules: Rules,
    planned: Rc<Vec<Planned>>,
    name: Entity<TextInput>,
    find: Entity<TextInput>,
    replace: Entity<TextInput>,
    prefix: Entity<TextInput>,
    suffix: Entity<TextInput>,
    start: Entity<TextInput>,
    focus: FocusHandle,
    top_scroll: ScrollHandle,
    scroll: UniformListScrollHandle,
    scrollbar_drag: ScrollbarDrag,
    _typed: Vec<Subscription>,
}

impl EventEmitter<RenamePageEvent> for RenamePage {}

impl Focusable for RenamePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The names in each of `folders`, lowercase; one that can't be listed has none, and what is
/// taken there is refused as it is renamed. Background thread.
fn names_in(services: &Services, folders: HashSet<PathBuf>) -> HashMap<PathBuf, HashSet<String>> {
    folders
        .into_iter()
        .map(|folder| {
            let names = services.fs.read_dir(&folder).map(|entries| {
                let entries = entries.flatten();
                entries.map(|e| e.name.to_lowercase()).collect()
            });
            (folder, names.unwrap_or_default())
        })
        .collect()
}

impl RenamePage {
    pub(crate) fn new(services: Services, items: Vec<Item>, cx: &mut Context<Self>) -> Self {
        let input = |cx: &mut Context<Self>| cx.new(|cx| TextInput::new("", cx).key_stop());
        let name = cx.new(|cx| TextInput::new(t!("rename_many.keep_name"), cx).key_stop());
        let (find, replace) = (input(cx), input(cx));
        let (prefix, suffix) = (input(cx), input(cx));
        let start = cx.new(|cx| {
            let mut input = TextInput::new("1", cx).key_stop();
            input.set_max_len(6);
            input
        });
        let typed = [&name, &find, &replace, &prefix, &suffix, &start]
            .map(|input| {
                cx.subscribe(input, |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Changed => this.read_rules(cx),
                    InputEvent::Confirm => this.apply(cx),
                    InputEvent::Cancel => cx.emit(RenamePageEvent::Close),
                })
            })
            .into();
        let folders = items
            .iter()
            .filter_map(|item| item.path.parent().map(PathBuf::from))
            .collect();
        let names = crate::ask::on_thread("rename-names", move || names_in(&services, folders));
        cx.spawn(async move |this, cx| {
            let names = names.await.unwrap_or_default();
            let _ = this.update(cx, |page, cx| {
                page.taken = Some(names);
                page.plan(cx);
            });
        })
        .detach();
        let mut page = Self {
            items,
            taken: None,
            rules: Rules {
                start: 1,
                ..Rules::default()
            },
            planned: Rc::default(),
            name,
            find,
            replace,
            prefix,
            suffix,
            start,
            focus: cx.focus_handle(),
            top_scroll: ScrollHandle::new(),
            scroll: UniformListScrollHandle::new(),
            scrollbar_drag: ScrollbarDrag::default(),
            _typed: typed,
        };
        page.plan(cx);
        page
    }

    fn read_rules(&mut self, cx: &mut Context<Self>) {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        self.rules.name = text(&self.name);
        self.rules.find = text(&self.find);
        self.rules.replace = text(&self.replace);
        self.rules.prefix = text(&self.prefix);
        self.rules.suffix = text(&self.suffix);
        self.rules.start = text(&self.start).trim().parse().unwrap_or(1);
        self.plan(cx);
    }

    fn plan(&mut self, cx: &mut Context<Self>) {
        let none = HashMap::new();
        let taken = self.taken.as_ref().unwrap_or(&none);
        self.planned = Rc::new(self.rules.plan(&self.items, taken));
        cx.notify();
    }

    fn going(&self) -> usize {
        self.planned.iter().filter(|p| p.goes()).count()
    }

    fn problems(&self) -> usize {
        let wrong = self.planned.iter().filter(|p| p.problem.is_some());
        wrong.count()
    }

    fn ready(&self) -> bool {
        self.taken.is_some() && self.problems() == 0 && self.going() > 0
    }

    fn apply(&self, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        let renames = self
            .items
            .iter()
            .zip(self.planned.iter())
            .filter(|(_, planned)| planned.goes())
            .map(|(item, planned)| (item.path.clone(), planned.new.clone()))
            .collect();
        cx.emit(RenamePageEvent::Rename(renames));
    }

    /// A text box with its name over it.
    fn labeled(
        label: String,
        input: &Entity<TextInput>,
        wide: f32,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .gap(theme::s_4())
            .w(theme::width_for_text(wide))
            .child(small(label.clone()))
            .child(crate::a11y::label_scope(label.into()))
            .child(field(input, window, cx))
            .into_any_element()
    }

    /// One of a row of choices.
    fn choice(
        id: (&'static str, usize),
        label: String,
        on: bool,
        act: impl Fn(&mut Rules) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .debug_selector(move || format!("{}-{}", id.0, id.1))
            .a11y_lazy(gpui::Role::RadioButton, || label.clone())
            .aria_toggled(crate::a11y::toggled(on))
            .key_stop()
            .h(theme::h_ctl_md())
            .px(theme::s_12())
            .flex()
            .items_center()
            .cursor_pointer()
            .text_size(theme::fs_12())
            .whitespace_nowrap()
            .map(|d| segment(d, on, theme::text_muted()))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                act(&mut this.rules);
                this.plan(cx);
            }))
            .into_any_element()
    }

    /// The letter case to give the names.
    fn cases(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cases = [
            (t!("rename_many.case_keep"), Case::Keep),
            (t!("rename_many.case_lower"), Case::Lower),
            (t!("rename_many.case_upper"), Case::Upper),
            (t!("rename_many.case_words"), Case::Words),
        ];
        cases
            .into_iter()
            .enumerate()
            .map(|(ix, (label, case))| {
                let on = self.rules.case == case;
                let set = move |rules: &mut Rules| rules.case = case;
                Self::choice(("rename-case", ix), label.into_owned(), on, set, cx)
            })
            .collect()
    }

    /// Where a number goes, if one does.
    fn numbers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let numbers = [
            (t!("rename_many.number_none"), Number::None),
            (t!("rename_many.number_before"), Number::Before),
            (t!("rename_many.number_after"), Number::After),
        ];
        numbers
            .into_iter()
            .enumerate()
            .map(|(ix, (label, number))| {
                let on = self.rules.number == number;
                let set = move |rules: &mut Rules| rules.number = number;
                Self::choice(("rename-number", ix), label.into_owned(), on, set, cx)
            })
            .collect()
    }

    fn render_rules(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let row = || div().flex().flex_wrap().items_end().gap(theme::s_12());
        let (cases, numbers) = (self.cases(cx), self.numbers(cx));
        let weak = cx.entity().downgrade();
        let date = div()
            .flex()
            .items_center()
            .gap(theme::s_8())
            .h(theme::h_ctl_md())
            .child(
                Switch::new("rename-date", self.rules.date)
                    .label(t!("rename_many.date").into_owned())
                    .key_stop()
                    .on_toggle(move |on, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.rules.date = on;
                            this.plan(cx);
                        });
                    }),
            )
            .child(small(t!("rename_many.date").into_owned()));
        let label = |text: std::borrow::Cow<'_, str>| text.into_owned();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(theme::s_12())
            .p(theme::s_16())
            .rounded(theme::r_12())
            .border_1()
            .border_color(theme::line())
            .bg(theme::wash())
            .child(
                row()
                    .child(Self::labeled(
                        label(t!("rename_many.name")),
                        &self.name,
                        220.,
                        window,
                        cx,
                    ))
                    .child(Self::labeled(
                        label(t!("rename_many.find")),
                        &self.find,
                        160.,
                        window,
                        cx,
                    ))
                    .child(Self::labeled(
                        label(t!("rename_many.replace")),
                        &self.replace,
                        160.,
                        window,
                        cx,
                    ))
                    .child(Self::labeled(
                        label(t!("rename_many.prefix")),
                        &self.prefix,
                        120.,
                        window,
                        cx,
                    ))
                    .child(Self::labeled(
                        label(t!("rename_many.suffix")),
                        &self.suffix,
                        120.,
                        window,
                        cx,
                    )),
            )
            .child(
                row()
                    .items_center()
                    .child(Segmented::new().children(cases))
                    .child(Segmented::new().children(numbers))
                    .when(self.rules.number != Number::None, |d| {
                        d.child(small(t!("rename_many.start").into_owned()))
                            .child(field(&self.start, window, cx).w(theme::width_for_text(72.)))
                    })
                    .child(date),
            )
            .into_any_element()
    }

    fn row(&self, ix: usize) -> Option<AnyElement> {
        let (item, planned) = (self.items.get(ix)?, self.planned.get(ix)?);
        let kind = if item.is_dir {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        let icon = entry_icon(
            &Entry::new(planned.old.as_str(), kind, 0, None, 0),
            theme::icon(),
        );
        let why = planned.problem.map(|problem| match problem {
            Problem::Name(err) => err.to_string(),
            Problem::Taken => t!("rename_many.taken").into_owned(),
            Problem::Twice => t!("rename_many.twice").into_owned(),
        });
        let changes = planned.old != planned.new;
        let label = crate::a11y::item_label(
            &planned.old,
            &[
                SharedString::from(planned.new.clone()),
                SharedString::from(why.clone().unwrap_or_default()),
            ],
        );
        let wrong = why.is_some();
        Some(
            div()
                .id(("rename-row", ix))
                .debug_selector(move || format!("rename-row-{ix}"))
                .a11y_row_text(label.into())
                .h(theme::h_ctl() + theme::s_4())
                .w_full()
                .px(theme::s_12())
                .flex()
                .items_center()
                .gap(theme::s_12())
                .rounded(theme::r_8())
                .text_size(theme::fs_13())
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme::text_muted())
                        .child(planned.old.clone()),
                )
                .child(
                    svg()
                        .path(Icon::ArrowRight.path())
                        .flex_none()
                        .size(theme::icon_sm())
                        .text_color(if changes {
                            theme::signal()
                        } else {
                            theme::text_subtle()
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .map(|d| match (wrong, changes) {
                            (true, _) => d.text_color(theme::danger()),
                            (false, true) => d.font_weight(theme::FW_STRONG),
                            (false, false) => d.text_color(theme::text_muted()),
                        })
                        .child(planned.new.clone()),
                )
                .child(
                    div()
                        .w(theme::width_for_text(280.))
                        .flex_none()
                        .truncate()
                        .text_size(theme::fs_12())
                        .text_color(theme::danger())
                        .children(why),
                )
                .into_any_element(),
        )
    }

    fn render_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (going, problems) = (self.going(), self.problems());
        let text = if problems > 0 {
            t!("rename_many.problems", count = format_count(problems))
        } else if going == 0 {
            t!("rename_many.nothing")
        } else {
            t!("rename_many.going", count = format_count(going))
        }
        .into_owned();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_8())
            .child(
                div()
                    .id("rename-status")
                    .a11y_live(gpui::Role::Status, text.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::fs_13())
                    .when(problems > 0, |d| d.text_color(theme::danger()))
                    .child(text),
            )
            .child(
                Button::new("rename-cancel", t!("confirm.cancel").into_owned())
                    .key_stop()
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(RenamePageEvent::Close);
                    })),
            )
            .child(
                Button::new("rename-apply", t!("menu.rename").into_owned())
                    .variant(ButtonVariant::Primary)
                    .icon(Icon::Rename)
                    .disabled(!self.ready())
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply(cx))),
            )
            .into_any_element()
    }
}

fn small(text: String) -> gpui::Div {
    div()
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(text)
}

impl Render for RenamePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        crate::keynav::set_view(Some(self.top_scroll.clone()));
        let list = item_list(
            "rename-rows",
            self.items.len(),
            &self.scroll,
            cx.processor(|this, range: Range<usize>, _, _| {
                range.filter_map(|ix| this.row(ix)).collect()
            }),
        );
        let list = scrolled(list, &self.scroll, &self.scrollbar_drag)
            .debug_selector(|| "rename-list".to_owned());
        let title = t!(
            "rename_many.heading",
            count = format_count(self.items.len())
        )
        .into_owned();
        div()
            .id("rename-many")
            .a11y(gpui::Role::Group, t!("rename_many.title"))
            .key_context("RenamePage")
            .track_focus(&self.focus)
            .size_full()
            .p(theme::s_20())
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .on_key_down(cx.listener(|_, e: &gpui::KeyDownEvent, window, cx| {
                let m = &e.keystroke.modifiers;
                match e.keystroke.key.as_str() {
                    "escape" => cx.emit(RenamePageEvent::Close),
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
                    .id("rename-title")
                    .a11y(gpui::Role::Heading, title.clone())
                    .aria_level(1)
                    .flex_none()
                    .map(theme::type_page_title)
                    .child(title),
            )
            .child(small(t!("rename_many.intro").into_owned()).flex_none())
            .child(self.render_rules(window, cx))
            .child(list)
            .child(self.render_bar(cx))
    }
}
