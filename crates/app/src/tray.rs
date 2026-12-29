// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The resident Arke's notification area icon and its menu.

pub(crate) mod menu;

use std::path::PathBuf;
use std::time::Instant;

use gpui::{App, Context, Window};

use crate::app_windows::{bring_to_front, last_window, open_explorer};
use crate::explorer::Services;
use crate::open_request::note_open_by;
use crate::platform::tray::TrayCommand;
use crate::shell::{KnownFolder, Place, PlaceKind};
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

/// A drive in the icon's menu: its name, where it is, and how much of it is free, of how much.
type Drive = (String, PathBuf, u64, u64);

/// The places the icon's menu offers, known before it is asked for.
#[derive(Clone, Default)]
struct Folders {
    /// The user's own.
    own: Vec<(KnownFolder, String, PathBuf)>,
    favorites: Vec<Named>,
    drives: Vec<Drive>,
}

static FOLDERS: parking_lot::Mutex<Folders> = parking_lot::Mutex::new(Folders {
    own: Vec::new(),
    favorites: Vec::new(),
    drives: Vec::new(),
});

/// At most so many favorites in the menu.
const FAVORITES: usize = 5;

/// The drives of `places` that say how full they are.
fn drives_of(places: &[Place]) -> Vec<Drive> {
    let drives = places.iter().filter_map(|place| match place.kind {
        PlaceKind::Drive {
            space: Some((free, total)),
            ..
        } if total > 0 => Some((place.label.clone(), place.path.clone(), free, total)),
        _ => None,
    });
    drives.collect()
}

/// Keeps [`FOLDERS`] as the system and the settings have them.
fn follow_folders(cx: &App, services: &Services, store: &gpui::Entity<settings::SettingsStore>) {
    let shell = std::sync::Arc::clone(&services.shell);
    let store = store.clone();
    cx.spawn(async move |cx| {
        let places = crate::ask::on_thread("tray-places", move || shell.load_places()).await;
        let places = places.unwrap_or_default();
        {
            let mut folders = FOLDERS.lock();
            folders.own = [
                KnownFolder::Downloads,
                KnownFolder::Desktop,
                KnownFolder::Documents,
            ]
            .into_iter()
            .filter_map(|kind| {
                let place = places
                    .iter()
                    .find(|place| place.kind == PlaceKind::Folder(kind))?;
                Some((kind, place.label.clone(), place.path.clone()))
            })
            .collect();
            folders.drives = drives_of(&places);
        }
        cx.update(|cx| {
            let read = move |store: &gpui::Entity<settings::SettingsStore>, cx: &App| {
                let settings = &store.read(cx).settings;
                let own: Vec<PathBuf> = (FOLDERS.lock().own.iter())
                    .map(|(_, _, path)| path.clone())
                    .collect();
                let mut favorites: Vec<Named> = Vec::new();
                for path in settings.favorites.iter().flatten().chain(&settings.pinned) {
                    let known =
                        own.contains(path) || favorites.iter().any(|(_, there)| there == path);
                    if !known && !settings.is_favorite_file(path) {
                        let name = workspace::favorite_label(settings, &places, path);
                        favorites.push((name, path.clone()));
                    }
                }
                favorites.truncate(FAVORITES);
                FOLDERS.lock().favorites = favorites;
            };
            read(&store, cx);
            cx.observe(&store, move |store, cx| read(&store, cx))
                .detach();
        });
    })
    .detach();
}

/// What an entry of the menu asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    /// A new window, also when there is one.
    NewWindow,
    /// The window used last, with the cursor in "Search this PC".
    Search,
    Folder(PathBuf),
    Space,
    Duplicates,
    Tidy,
    RecycleBin,
    Studio,
    Settings,
    /// Looks for an update now.
    CheckUpdates,
    /// The update that was found: its notes, with Download.
    Update,
    ToggleTakeover,
    /// Quits Arke and starts it again.
    Restart,
    Quit,
}

/// The version of an update that was found and isn't installed.
fn found_update(cx: &App) -> Option<String> {
    match update::UpdateState::get(cx) {
        update::UpdateState::Available(r) if !update_quiet::hidden(cx) => Some(r.version),
        _ => None,
    }
}

/// This copy brings its own updates.
fn checks_updates() -> bool {
    !crate::build_info::RELEASES_REPO.is_empty() && update::package_manager().is_none()
}

/// Does what the icon asked for.
fn obey(command: TrayCommand, services: &Services, cx: &mut App) {
    platform::tray::apply_activation_token(cx);
    match command {
        // Brings back the window used last (restored if minimized); a new window only when none is
        // open, so repeated or double clicks don't pile up windows.
        TrayCommand::Open => in_window(services, cx, |_, _, _| {}),
        TrayCommand::Menu(x, y) => menu::open((x, y), services, cx),
        TrayCommand::ToggleTakeover => act(Ask::ToggleTakeover, services, cx),
        TrayCommand::Update => act(Ask::Update, services, cx),
        TrayCommand::Quit => act(Ask::Quit, services, cx),
    }
}

/// Does what an entry of the menu asks for.
fn act(ask: Ask, services: &Services, cx: &mut App) {
    match ask {
        Ask::NewWindow => {
            note_open_by("notification area icon", "a new window asked for");
            if open_explorer(cx, services, None, None, Instant::now()) {
                cx.activate(true);
            }
        }
        Ask::Search => crate::open_request::bring_forward_to_search(cx, services),
        Ask::Folder(path) => {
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
        Ask::Space => in_window(services, cx, workspace::Workspace::open_space),
        Ask::Duplicates => in_window(services, cx, workspace::Workspace::find_duplicates),
        Ask::Tidy => in_window(services, cx, workspace::Workspace::open_tidy),
        Ask::RecycleBin => in_window(services, cx, |ws, window, cx| {
            ws.open_recycle(true, window, cx);
        }),
        Ask::Studio => in_window(services, cx, |ws, window, cx| {
            ws.open_studio(workspace::StudioTab::Logo, window, cx);
        }),
        Ask::Settings => in_window(services, cx, |ws, window, cx| {
            ws.open_settings(&workspace::OpenSettings, window, cx);
        }),
        Ask::CheckUpdates => {
            in_window(services, cx, workspace::Workspace::open_update_card);
            let store = settings::SettingsStore::global(cx);
            let channel = store.read(cx).settings.update_channel();
            update::start_check(channel, cx);
        }
        Ask::ToggleTakeover => {
            toggle_takeover(cx);
        }
        Ask::Restart => update::start_again(cx),
        Ask::Quit => quit(cx),
        // The window used last (or a new one) shows the update's notes, with Download.
        Ask::Update => {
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
        platform::tray::set_update(found_update(cx));
    })
    .detach();
}
