// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The notification area icon of the resident Arke (Windows: `windows/tray.rs`): what it can
//! ask of Arke.

/// What the icon or its menu asks for; queued for the UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    /// Open a new window
    Open,
    /// Switch "Open folders in Arke" (the setting) on or off
    ToggleTakeover,
    /// Quit Arke
    Quit,
    /// Show the update that was found (its notes and Download)
    Update,
    /// Show the menu for a click at this place of the screen (physical pixels). Windows only:
    /// the others draw it themselves
    Menu(i32, i32),
}
