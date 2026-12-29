// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The resident Arke's notification area icon and its menu.

use std::path::PathBuf;
use std::time::Instant;

use gpui::{App, Context, Window};

use crate::app_windows::{bring_to_front, last_window, open_explorer};
use crate::explorer::Services;
use crate::open_request::note_open_by;
use crate::platform::tray::TrayCommand;
use crate::shell::{KnownFolder, PlaceKind};
use crate::{platform, settings, update, update_quiet, workspace};

/// "Quit" of the icon's menu and of the palette. The icon goes as Arke quits (`install_tray`),
/// which may wait for a copy.
pub(crate) fn quit(cx: &mut App) {
    update_quiet::quit(update_quiet::QuitReason::User, cx);
}

/// "Open folders in Arke" of the icon's menu and of the palette: turns it on or off, and says
/// which it is now. On needs Arke in the background to answer.
pub(crate) fn toggle_takeover(cx: &mut App) -> bool {
    settings::SettingsStore::global(cx).update(cx, |store, cx| {
        let on = !store.settings.folders_open_in_arke();
        store.update(|st| st.open_folders(on), cx);
        on
    })
}

/// A folder in the icon's menu: its name and where it is.
type Named = (String, PathBuf);

/// The folders the icon's menu offers: the user's own and the favorites.
static FOLDERS: parking_lot::Mutex<(Vec<Named>, Vec<Named>)> =
    parking_lot::Mutex::new((Vec::new(), Vec::new()));

/// At most so many favorites in the menu.
const FAVORITES: usize = 20;

/// Keeps [`FOLDERS`] as the system and the settings have them.
fn follow_folders(cx: &App, services: &Services, store: &gpui::Entity<settings::SettingsStore>) {
    let shell = std::sync::Arc::clone(&services.shell);
    let store = store.clone();
    cx.spawn(async move |cx| {
        let places = crate::ask::on_thread("tray-places", move || shell.load_places()).await;
        let places = places.unwrap_or_default();
        FOLDERS.lock().0 = [
            KnownFolder::Downloads,
            KnownFolder::Desktop,
            KnownFolder::Documents,
        ]
        .into_iter()
        .filter_map(|kind| {
            let place = places
                .iter()
                .find(|place| place.kind == PlaceKind::Folder(kind))?;
            Some((place.label.clone(), place.path.clone()))
        })
        .collect();
        cx.update(|cx| {
            let read = move |store: &gpui::Entity<settings::SettingsStore>, cx: &App| {
                let settings = &store.read(cx).settings;
                let mut favorites: Vec<Named> = Vec::new();
                for path in settings.favorites.iter().flatten().chain(&settings.pinned) {
                    let known = favorites.iter().any(|(_, there)| there == path);
                    if !known && !settings.is_favorite_file(path) {
                        let name = workspace::favorite_label(settings, &places, path);
                        favorites.push((name, path.clone()));
                    }
                }
                favorites.truncate(FAVORITES);
                FOLDERS.lock().1 = favorites;
            };
            read(&store, cx);
            cx.observe(&store, move |store, cx| read(&store, cx))
                .detach();
        });
    })
    .detach();
}

/// The menu of the icon, in the language shown now: with the version of the update found (if any)
/// and whether folders open in Arke.
#[cfg(windows)]
pub(crate) fn menu(update: Option<&str>, takeover: bool) -> Vec<platform::tray::Line> {
    use platform::tray::Line;

    // An "&" in a menu's text underlines the letter after it.
    let entry = |text: &str, ask| Line::Entry(text.replace('&', "&&"), ask);
    let mut lines = Vec::new();
    if let Some(version) = update {
        let text = t!("tray.update", version = version);
        lines.extend([entry(&text, TrayCommand::Update), Line::Separator]);
    }
    lines.extend([
        entry(&t!("tray.open"), TrayCommand::NewWindow),
        Line::Separator,
    ]);
    let (own, favorites) = FOLDERS.lock().clone();
    let mut named = own
        .iter()
        .chain(&favorites)
        .enumerate()
        .map(|(ix, (name, _))| entry(name, TrayCommand::Folder(ix)));
    lines.extend(named.by_ref().take(own.len()));
    let favorites: Vec<Line> = named.collect();
    if !favorites.is_empty() {
        lines.push(Line::Menu(t!("tray.favorites").into_owned(), favorites));
    }
    lines.extend([
        Line::Separator,
        entry(&t!("space.title"), TrayCommand::Space),
        entry(&t!("recycle.title"), TrayCommand::RecycleBin),
        entry(&t!("settings.title"), TrayCommand::Settings),
        Line::Separator,
    ]);
    // A copy that registers nothing with Windows can't take them.
    if !crate::paths::is_portable() {
        let text = t!("tray.takeover").into_owned();
        lines.push(Line::Switch(text, TrayCommand::ToggleTakeover, takeover));
    }
    if checks_updates() {
        lines.push(entry(&t!("tray.check_updates"), TrayCommand::CheckUpdates));
    }
    if !matches!(lines.last(), Some(Line::Separator)) {
        lines.push(Line::Separator);
    }
    lines.extend([
        entry(&t!("tray.restart"), TrayCommand::Restart),
        entry(&t!("tray.quit"), TrayCommand::Quit),
    ]);
    lines
}

/// This copy brings its own updates.
#[cfg(windows)]
fn checks_updates() -> bool {
    !crate::build_info::RELEASES_REPO.is_empty() && update::package_manager().is_none()
}

/// Does what the icon or its menu asked for.
fn obey(command: TrayCommand, services: &Services, cx: &mut App) {
    platform::tray::apply_activation_token(cx);
    match command {
        // Brings back the window used last (restored if minimized); a new window only when none is
        // open, so repeated or double clicks don't pile up windows.
        TrayCommand::Open => in_window(services, cx, |_, _, _| {}),
        TrayCommand::NewWindow => {
            note_open_by("notification area icon", "a new window asked for");
            if open_explorer(cx, services, None, None, Instant::now()) {
                cx.activate(true);
            }
        }
        TrayCommand::Folder(ix) => {
            let (own, favorites) = FOLDERS.lock().clone();
            let Some((_, path)) = own.into_iter().chain(favorites).nth(ix) else {
                return;
            };
            if last_window(cx).is_some() {
                in_window(services, cx, |ws, window, cx| {
                    let end = ws.tabs_len();
                    ws.open_folder_tab(path, end, true, window, cx);
                });
            } else {
                note_open_by("notification area icon", "a folder asked for");
                if open_explorer(cx, services, Some(path), None, Instant::now()) {
                    cx.activate(true);
                }
            }
        }
        TrayCommand::Space => in_window(services, cx, workspace::Workspace::open_space),
        TrayCommand::RecycleBin => in_window(services, cx, |ws, window, cx| {
            ws.open_recycle(true, window, cx);
        }),
        TrayCommand::Settings => in_window(services, cx, |ws, window, cx| {
            ws.open_settings(&workspace::OpenSettings, window, cx);
        }),
        TrayCommand::CheckUpdates => {
            in_window(services, cx, workspace::Workspace::open_update_card);
            let store = settings::SettingsStore::global(cx);
            let channel = store.read(cx).settings.update_channel();
            update::start_check(channel, cx);
        }
        TrayCommand::ToggleTakeover => {
            toggle_takeover(cx);
        }
        TrayCommand::Restart => update::start_again(cx),
        TrayCommand::Quit => quit(cx),
        // The window used last (or a new one) shows the update's notes, with Download.
        TrayCommand::Update => {
            if let update::UpdateState::Available(release) = update::UpdateState::get(cx) {
                in_window(services, cx, |ws, window, cx| {
                    let mode = workspace::whats_new_page::Mode::Available(release);
                    ws.open_whats_new(mode, window, cx);
                });
            }
        }
    }
}

/// Brings the window used last to the front, or a new one when there is none, and does `what` in
/// it.
fn in_window(
    services: &Services,
    cx: &mut App,
    what: impl FnOnce(&mut workspace::Workspace, &mut Window, &mut Context<workspace::Workspace>),
) {
    let window = last_window(cx).or_else(|| {
        note_open_by("notification area icon", "clicked with no window open");
        open_explorer(cx, services, None, None, Instant::now())
            .then(|| last_window(cx))
            .flatten()
    });
    let Some(window) = window else {
        return;
    };
    // Ignored: the window closed meanwhile.
    let _ = window.update(cx, |ws, window, cx| {
        bring_to_front(window, None);
        what(ws, window, cx);
    });
    cx.activate(true);
}

/// Resident mode: a notification area icon so Arke is reachable with all windows closed (left click
/// opens a window, the menu can quit). `ARKE_NO_TRAY` skips it (temporary processes for automated
/// tests and screenshots).
pub(crate) fn install_tray(
    cx: &mut App,
    services: &Services,
    store: &gpui::Entity<settings::SettingsStore>,
) {
    if std::env::var_os("ARKE_NO_TRAY").is_some() {
        return;
    }
    let Some(commands) = platform::tray::install() else {
        return;
    };
    // The setting can turn it off: add or remove when settings load or change. This runs on every
    // settings save (folder changes included), so do nothing and log nothing if the state is
    // unchanged.
    let last = std::cell::Cell::new(None);
    let show = move |on: bool| {
        if last.replace(Some(on)) == Some(on) {
            return;
        }
        if !platform::tray::set_visible(on) {
            log::warn!("cannot add notification area icon");
        } else if on {
            log::info!("notification area icon added");
        }
    };
    show(store.read(cx).settings.tray_icon);
    cx.observe(store, move |store, cx| {
        show(store.read(cx).settings.tray_icon);
    })
    .detach();
    follow_folders(cx, services, store);
    let services = services.clone();
    cx.spawn(async move |cx| {
        while let Ok(command) = commands.recv_async().await {
            cx.update(|cx| obey(command, &services, cx));
        }
    })
    .detach();
    // Quitting from elsewhere (arke --quit, last window closed) also removes the icon, so no ghost
    // icon lingers until hovered.
    cx.on_app_quit(|_| async { platform::tray::remove() })
        .detach();
    // The menu offers an update that was found (and not yet installed).
    cx.observe_global::<update::UpdateState>(|cx| {
        platform::tray::set_update(match update::UpdateState::get(cx) {
            update::UpdateState::Available(r) if !update_quiet::hidden(cx) => Some(r.version),
            _ => None,
        });
    })
    .detach();
}
