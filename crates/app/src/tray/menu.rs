// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The menu of the notification area icon, as `BuzzPrint`'s: a window of its own with the logo and
//! how many windows are open, the user's folders, the last ones visited, how full the drives are,
//! and the pages. It goes when anything else is clicked, on Escape, and with what is chosen; the
//! arrows and Enter work it too.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, FocusHandle, Focusable, FontWeight, KeyBinding,
    Pixels, Point, Render, SharedString, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, actions, canvas, div, linear_color_stop, linear_gradient,
    prelude::*, px, relative, size, svg,
};

use super::{Ask, Drive, FOLDERS, Folders};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::explorer::Services;
use crate::popup::{self, ScreenRect};
use crate::settings::SettingsStore;
use crate::shell::KnownFolder;
use crate::theme::{self, UiFont as _};
use crate::workspace::Workspace;

actions!(
    tray_menu,
    [
        TrayMenuNext,
        TrayMenuPrevious,
        TrayMenuChoose,
        TrayMenuClose
    ]
);

const CONTEXT: &str = "TrayMenu";
/// How wide it is, at 100%.
const WIDE: f32 = 324.;
/// The room around it for its shadow.
const ROOM: f32 = 24.;
/// How many of the last folders, and of the drives, it shows.
const RECENT: usize = 3;
const DRIVES: usize = 3;

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", TrayMenuNext, Some(CONTEXT)),
        KeyBinding::new("tab", TrayMenuNext, Some(CONTEXT)),
        KeyBinding::new("up", TrayMenuPrevious, Some(CONTEXT)),
        KeyBinding::new("shift-tab", TrayMenuPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", TrayMenuChoose, Some(CONTEXT)),
        KeyBinding::new("space", TrayMenuChoose, Some(CONTEXT)),
        KeyBinding::new("escape", TrayMenuClose, Some(CONTEXT)),
    ]);
}

/// What it shows, as it was when it opened.
struct Shown {
    folders: Folders,
    recent: Vec<PathBuf>,
    windows: usize,
    update: Option<String>,
    /// Whether folders open in Arke; `None` where they can't.
    takeover: Option<bool>,
    checks_updates: bool,
}

impl Shown {
    fn now(cx: &mut App) -> Self {
        let store = SettingsStore::global(cx).read(cx);
        let folders = FOLDERS.lock().clone();
        let offered = |path: &PathBuf| {
            folders.own.iter().any(|(_, _, own)| own == path)
                || folders.favorites.iter().any(|(_, own)| own == path)
        };
        let recent = store.state.get().recent.clone();
        Self {
            recent: (recent.into_iter())
                .filter(|path| !offered(path) && path.file_name().is_some())
                .take(RECENT)
                .collect(),
            folders,
            windows: (cx.windows().into_iter())
                .filter(|w| w.downcast::<Workspace>().is_some())
                .count(),
            update: super::found_update(cx),
            // A copy that registers nothing with Windows can't take them.
            takeover: (!crate::paths::is_portable()).then(|| store.settings.folders_open_in_arke()),
            checks_updates: super::checks_updates(),
        }
    }
}

pub(crate) struct TrayMenu {
    services: Services,
    focus: FocusHandle,
    shown: Shown,
    /// Where the icon was clicked, in physical pixels of the screen.
    clicked: (i32, i32),
    /// Where its window was last put.
    put: Rc<Cell<Option<ScreenRect>>>,
    /// Its window was the active one: once another is, it goes.
    was_active: bool,
    /// The entry under the pointer, or the arrows.
    at: Option<usize>,
    /// What each entry drawn asks for.
    asks: Vec<Ask>,
}

impl Focusable for TrayMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Where a menu `panel` large (physical pixels) goes for a click at `at`: over it, as the icon is
/// at the bottom of the screen; under it where the taskbar is at the top; always inside `work`.
fn place(at: (i32, i32), panel: (i32, i32), work: ScreenRect) -> ScreenRect {
    let left = (at.0 - panel.0 / 2)
        .min(work.right - panel.0)
        .max(work.left);
    let above = at.1.min(work.bottom) - panel.1;
    let top = if above >= work.top {
        above
    } else {
        at.1.min(work.bottom - panel.1).max(work.top)
    };
    ScreenRect::new(left, top, panel.0, panel.1)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a length on the screen, far below the limit"
)]
fn physical(length: Pixels, scale: f32) -> i32 {
    (f32::from(length) * scale).round() as i32
}

/// Opens it for a click at `clicked` (physical pixels of the screen).
pub(crate) fn open(clicked: (i32, i32), services: &Services, cx: &mut App) {
    // One is enough: the click that asks for another closes it, but maybe later than this.
    for window in cx.windows() {
        if let Some(window) = window.downcast::<TrayMenu>() {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    }
    let monitor = popup::monitor_near(clicked.0, clicked.1);
    let start = size(
        theme::scaled_px(WIDE) + px(ROOM * 2.),
        px(f32::from(i16::try_from(monitor.work.height()).unwrap_or(i16::MAX)) / monitor.scale),
    );
    let services = services.clone();
    let shell = Arc::clone(&services.shell);
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(Point::default(), start))),
            titlebar: None,
            // Shown once it is known how tall it is, and so where it goes.
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        |window, cx| {
            crate::workspace::apply_theme(window, cx);
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            cx.new(|cx| TrayMenu::new(services, clicked, window, cx))
        },
    );
    let window = match opened {
        Ok(window) => window,
        Err(err) => {
            log::warn!("notification area icon: no menu: {err:#}");
            return;
        }
    };
    // How full the drives are now.
    cx.spawn(async move |cx| {
        let places = crate::ask::on_thread("tray-drives", move || shell.load_places()).await;
        let Some(places) = places else {
            return;
        };
        let drives = super::drives_of(&places);
        FOLDERS.lock().drives.clone_from(&drives);
        // Ignored: it was closed meanwhile.
        let _ = window.update(cx, |menu, _, cx| {
            menu.shown.folders.drives = drives;
            cx.notify();
        });
    })
    .detach();
}

impl TrayMenu {
    fn new(
        services: Services,
        clicked: (i32, i32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |this: &mut Self, window, _| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                window.remove_window();
            }
        })
        .detach();
        Self {
            services,
            focus,
            shown: Shown::now(cx),
            clicked,
            put: Rc::default(),
            was_active: false,
            at: None,
            asks: Vec::new(),
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(last) = self.asks.len().checked_sub(1) else {
            return;
        };
        self.at = Some(match (self.at, by > 0) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) => (at + 1) % (last + 1),
            (Some(at), false) => at.checked_sub(1).unwrap_or(last),
        });
        cx.notify();
    }

    fn choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.asks.get(ix).cloned() else {
            return;
        };
        window.remove_window();
        let services = self.services.clone();
        // Once this window is gone: what is asked for looks at which are open.
        cx.defer(move |cx| super::act(ask, &services, cx));
    }

    /// Makes `element` the next entry: it asks for `ask`.
    fn entry(
        &mut self,
        element: gpui::Div,
        name: impl Into<SharedString>,
        ask: Ask,
        cx: &Context<Self>,
    ) -> AnyElement {
        let ix = self.asks.len();
        let danger = ask == Ask::Quit;
        self.asks.push(ask);
        element
            .id(("tray-entry", ix))
            .debug_selector(move || format!("tray-entry-{ix}"))
            .a11y_button(name)
            .cursor_pointer()
            .when(self.at == Some(ix), |d| {
                d.bg(if danger {
                    theme::danger_wash(false)
                } else {
                    theme::wash_strong()
                })
            })
            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                if *on {
                    this.at = Some(ix);
                } else if this.at == Some(ix) {
                    this.at = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.choose(ix, window, cx);
            }))
            .into_any_element()
    }

    /// A row: an icon, a name, and what goes at its end.
    fn row(
        &mut self,
        icon: Icon,
        name: impl Into<SharedString>,
        end: Option<AnyElement>,
        ask: Ask,
        cx: &Context<Self>,
    ) -> AnyElement {
        let name = name.into();
        let ink = if ask == Ask::Quit {
            theme::danger()
        } else {
            theme::text()
        };
        let row = div()
            .flex()
            .items_center()
            .gap(theme::s_12())
            .h(theme::scaled_px(32.))
            .px(theme::s_12())
            .rounded(theme::r_8())
            .text_color(ink)
            .child(glyph(icon, ink != theme::text()))
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .children(end);
        self.entry(row, name, ask, cx)
    }

    /// A folder as a pill.
    fn chip(&mut self, icon: Icon, name: String, path: PathBuf, cx: &Context<Self>) -> AnyElement {
        let chip = div()
            .flex()
            .items_center()
            .gap(theme::s_6())
            .h(theme::scaled_px(27.))
            .max_w_full()
            .px(theme::s_8())
            .rounded(theme::R_FULL)
            .border_1()
            .border_color(theme::line_strong())
            .text_size(theme::fs_12())
            .child(glyph(icon, false))
            .child(div().min_w_0().truncate().child(name.clone()));
        self.entry(chip, name, Ask::Folder(path), cx)
    }

    fn drive(&mut self, (name, path, free, total): Drive, cx: &Context<Self>) -> AnyElement {
        #[expect(clippy::cast_precision_loss, reason = "a share, drawn")]
        let used = 1. - (free as f32 / total as f32).clamp(0., 1.);
        let space = t!(
            "home.space",
            free = arke_core::format::format_size(free),
            total = arke_core::format::format_size(total)
        );
        let full = if used > 0.9 {
            theme::danger()
        } else {
            theme::signal()
        };
        let drive = div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(theme::s_6())
            .px(theme::s_12())
            .py(theme::s_6())
            .rounded(theme::r_8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .child(glyph(Icon::Drive, false))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(theme::type_detail(div().flex_none()).child(space.into_owned())),
            )
            .child(
                div()
                    .h(theme::scaled_px(4.))
                    .rounded(theme::R_FULL)
                    .bg(theme::wash_strong())
                    .child(
                        div()
                            .h_full()
                            .w(relative(used))
                            .rounded(theme::R_FULL)
                            .bg(full),
                    ),
            );
        self.entry(drive, name, Ask::Folder(path), cx)
    }

    /// The logo, the name, and whether windows are open.
    fn head(&self, cx: &App) -> AnyElement {
        let windows = self.shown.windows;
        let (state, dot) = if windows == 0 {
            (t!("tray.background"), theme::text_subtle())
        } else {
            (tn!("tray.windows", windows), theme::signal())
        };
        div()
            .flex()
            .items_center()
            .px(theme::s_12())
            .pt(theme::s_12())
            .pb(theme::s_12())
            .child(crate::brand::sidebar_mark(cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .pl(theme::s_4())
                    .font_weight(FontWeight::BOLD)
                    .child("BUZZ")
                    .child(div().text_color(theme::signal()).child("EXPLORER")),
            )
            .child(
                pill()
                    .rounded(theme::R_FULL)
                    .child(div().size(theme::s_6()).rounded(theme::R_FULL).bg(dot))
                    .child(state.into_owned()),
            )
            .into_any_element()
    }

    /// The entries, by groups. Fills `asks`, in the order they are drawn.
    fn groups(&mut self, cx: &Context<Self>) -> Vec<AnyElement> {
        self.asks.clear();
        let mut all = Vec::new();
        if let Some(version) = self.shown.update.clone() {
            let text = t!("tray.update", version = version).into_owned();
            let update = self.row(Icon::Update, text, None, Ask::Update, cx);
            all.push(
                div()
                    .mt(theme::s_8())
                    .rounded(theme::r_8())
                    .bg(theme::signal_wash())
                    .child(update)
                    .into_any_element(),
            );
        }
        all.push(heading(&t!("tray.group_open")));
        all.push(self.row(Icon::Window, t!("tray.open"), None, Ask::NewWindow, cx));
        // The one key that works in every program, if there is one.
        let key = crate::commands::key_now(crate::global_hotkey::COMMAND_ID, cx)
            .map(|key| pill().child(key).into_any_element());
        let search = t!("scope.widen_computer");
        all.push(self.row(Icon::Search, search, key, Ask::Search, cx));

        let Folders {
            own,
            favorites,
            drives,
        } = self.shown.folders.clone();
        if !(own.is_empty() && favorites.is_empty()) {
            all.push(heading(&t!("tray.group_folders")));
            let own = own.into_iter().map(|(kind, name, path)| {
                let icon = match kind {
                    KnownFolder::Desktop => Icon::KfDesktop,
                    KnownFolder::Documents => Icon::KfDocuments,
                    _ => Icon::KfDownload,
                };
                (icon, name, path)
            });
            let favorites = (favorites.into_iter()).map(|(name, path)| (Icon::Pin, name, path));
            let chips: Vec<AnyElement> = (own.chain(favorites))
                .map(|(icon, name, path)| self.chip(icon, name, path, cx))
                .collect();
            all.push(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme::s_6())
                    .px(theme::s_12())
                    .py(theme::s_2())
                    .children(chips)
                    .into_any_element(),
            );
        }
        let recent = self.shown.recent.clone();
        if !recent.is_empty() {
            all.push(heading(&t!("tray.group_recent")));
            for path in recent {
                let (name, inside) = named(&path);
                let inside = theme::type_detail(div())
                    .max_w(theme::scaled_px(120.))
                    .truncate()
                    .child(inside)
                    .into_any_element();
                all.push(self.row(Icon::History, name, Some(inside), Ask::Folder(path), cx));
            }
        }
        if !drives.is_empty() {
            all.push(heading(&t!("tray.group_drives")));
            for drive in drives.into_iter().take(DRIVES) {
                all.push(self.drive(drive, cx));
            }
        }
        all.push(heading("BuzzExplorer"));
        all.push(self.row(Icon::Space, t!("space.title"), None, Ask::Space, cx));
        all.push(self.row(
            Icon::Copy,
            t!("space.find_copies"),
            None,
            Ask::Duplicates,
            cx,
        ));
        all.push(self.row(Icon::KfDownload, t!("tidy.title"), None, Ask::Tidy, cx));
        all.push(self.row(Icon::Trash, t!("recycle.title"), None, Ask::RecycleBin, cx));
        all.push(self.row(Icon::Smile, t!("studio.title"), None, Ask::Studio, cx));
        all.push(self.row(
            Icon::Settings,
            t!("settings.title"),
            None,
            Ask::Settings,
            cx,
        ));
        if let Some(on) = self.shown.takeover {
            let check = on.then(|| glyph(Icon::Check, true));
            let text = t!("tray.takeover");
            all.push(self.row(Icon::Open, text, check, Ask::ToggleTakeover, cx));
        }
        if self.shown.checks_updates && self.shown.update.is_none() {
            let text = t!("tray.check_updates");
            all.push(self.row(Icon::Update, text, None, Ask::CheckUpdates, cx));
        }
        all
    }

    /// Starting again and quitting, with the version.
    fn foot(&mut self, cx: &Context<Self>) -> [AnyElement; 2] {
        let version = theme::type_mono(div())
            .text_color(theme::text_subtle())
            .child(concat!("v", env!("CARGO_PKG_VERSION")))
            .into_any_element();
        [
            self.row(Icon::Refresh, t!("tray.restart"), None, Ask::Restart, cx),
            self.row(Icon::Power, t!("tray.quit"), Some(version), Ask::Quit, cx),
        ]
    }

    /// Puts the window where the panel, drawn `panel` large, fits it.
    fn fit(&self) -> impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let (clicked, put) = (self.clicked, Rc::clone(&self.put));
        move |panel, window, cx| {
            let monitor = popup::monitor_near(clicked.0, clicked.1);
            let room = physical(px(ROOM), monitor.scale);
            let large = (
                physical(panel.size.width, monitor.scale),
                physical(panel.size.height, monitor.scale),
            );
            let at = place(clicked, large, monitor.work);
            let frame = ScreenRect::new(
                at.left - room,
                at.top - room,
                large.0 + room * 2,
                large.1 + room * 2,
            );
            let first = put.replace(Some(frame));
            if first == Some(frame) {
                return;
            }
            popup::put_at(window, frame, cx);
            if first.is_none() {
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    // Ignored: it was closed meanwhile.
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                })
                .detach();
            }
        }
    }
}

/// `path`'s own name, and that of the folder it is in.
fn named(path: &Path) -> (String, String) {
    let name = |path: &Path| {
        path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    };
    (name(path), path.parent().map_or_else(String::new, name))
}

fn glyph(icon: Icon, strong: bool) -> AnyElement {
    svg()
        .path(icon.path())
        .size(theme::scaled_px(16.))
        .flex_none()
        .when(!strong, |s| s.text_color(theme::text_muted()))
        .when(strong, |s| {
            s.text_color(if icon == Icon::Power {
                theme::danger()
            } else {
                theme::signal()
            })
        })
        .into_any_element()
}

fn heading(text: &str) -> AnyElement {
    theme::type_caption(div())
        .px(theme::s_12())
        .pt(theme::s_12())
        .pb(theme::s_4())
        .font_weight(theme::FW_STRONG)
        .child(text.to_uppercase())
        .into_any_element()
}

/// The frame of a key, or of a word about something.
fn pill() -> gpui::Div {
    theme::type_mono(div())
        .flex()
        .flex_none()
        .items_center()
        .gap(theme::s_6())
        .px(theme::s_8())
        .py(theme::s_2())
        .rounded(theme::r_4())
        .border_1()
        .border_color(theme::line_strong())
        .bg(theme::wash())
        .text_color(theme::text_muted())
}

impl Render for TrayMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let groups = self.groups(cx);
        let foot = self.foot(cx);
        let monitor = popup::monitor_near(self.clicked.0, self.clicked.1);
        let tallest = f32::from(i16::try_from(monitor.work.height()).unwrap_or(i16::MAX));
        let line = linear_gradient(
            90.,
            linear_color_stop(theme::signal(), 0.),
            linear_color_stop(theme::faded(theme::signal(), 0.), 1.),
        );
        let fit = self.fit();
        div()
            .size_full()
            .overflow_hidden()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &TrayMenuNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &TrayMenuPrevious, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &TrayMenuChoose, window, cx| {
                if let Some(ix) = this.at {
                    this.choose(ix, window, cx);
                }
            }))
            .on_action(|_: &TrayMenuClose, window, _| window.remove_window())
            .ui_font()
            .text_size(theme::fs_14())
            .text_color(theme::text())
            .child(
                div()
                    .id("tray-menu")
                    .debug_selector(|| "tray-menu".to_owned())
                    .a11y(gpui::Role::Menu, "BuzzExplorer")
                    .absolute()
                    .left(px(ROOM))
                    .top(px(ROOM))
                    .w(theme::scaled_px(WIDE))
                    .max_h(px(tallest / monitor.scale))
                    .flex()
                    .flex_col()
                    .rounded(theme::r_12())
                    .border_1()
                    .border_color(theme::line_strong())
                    .bg(theme::overlay())
                    .shadow(theme::elev_menu())
                    .child(self.head(cx))
                    .child(div().flex_none().h(px(1.)).mx(theme::s_12()).bg(line))
                    .child(
                        div()
                            .id("tray-groups")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(theme::s_4())
                            .pb(theme::s_8())
                            .children(groups),
                    )
                    .child(
                        div()
                            .flex_none()
                            .p(theme::s_4())
                            .border_t_1()
                            .border_color(theme::line())
                            .children(foot),
                    )
                    .child(
                        canvas(fit, |_, (), _, _| {})
                            .absolute()
                            .top(px(-1.))
                            .left(px(-1.))
                            .right(px(-1.))
                            .bottom(px(-1.)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Over the icon, inside the screen; under it with the taskbar at the top.
    #[test]
    fn it_opens_where_it_fits() {
        let work = ScreenRect::new(0, 0, 1920, 1040);
        let at = |x, y, tall| {
            let place = place((x, y), (300, tall), work);
            (place.left, place.top, place.bottom)
        };
        assert_eq!(at(1000, 900, 500), (850, 400, 900));
        // On the taskbar, near the corner.
        assert_eq!(at(1900, 1060, 500), (1620, 540, 1040));
        assert_eq!(at(1000, 10, 500), (850, 10, 510));
        // Taller than what is over it.
        assert_eq!(at(1000, 900, 1000), (850, 40, 1040));
    }

    #[test]
    fn a_folder_is_named_with_the_one_it_is_in() {
        let path = PathBuf::from("root").join("clients").join("acme");
        assert_eq!(named(&path), ("acme".to_owned(), "clients".to_owned()));
    }
}
