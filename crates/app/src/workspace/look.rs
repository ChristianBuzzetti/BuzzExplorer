// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The window's look: light or dark, palette, accent and the other appearance settings, applied from settings and the system.

use gpui::{App, Context, Window, WindowAppearance};

use super::Workspace;
use crate::explorer::Explorer;
use crate::settings::SettingsStore;
use crate::theme;

/// Actual accent color for the setting; `None` is the default Arke orange.
pub(crate) fn chosen_accent(accent: crate::settings::Accent) -> Option<u32> {
    match accent {
        crate::settings::Accent::Arke => None,
        // Fall back to the default if the system color cannot be read.
        crate::settings::Accent::Windows => crate::platform::sys::system_accent(),
        crate::settings::Accent::Color(color) => Some(color),
    }
}

/// The theme's dark style for the setting.
pub(super) const fn dark_style(shade: crate::settings::DarkShade) -> theme::DarkStyle {
    use crate::settings::DarkShade;
    match shade {
        DarkShade::Black => theme::DarkStyle::Black,
        DarkShade::Gray => theme::DarkStyle::Gray,
        DarkShade::Pure => theme::DarkStyle::Pure,
        DarkShade::Midnight => theme::DarkStyle::Midnight,
        DarkShade::Cosmos => theme::DarkStyle::Cosmos,
        DarkShade::Stellar => theme::DarkStyle::Stellar,
        DarkShade::Abyss => theme::DarkStyle::Abyss,
        DarkShade::Teal => theme::DarkStyle::Teal,
        DarkShade::Nord => theme::DarkStyle::Nord,
        DarkShade::Dracula => theme::DarkStyle::Dracula,
        DarkShade::Catppuccin => theme::DarkStyle::Catppuccin,
        DarkShade::Synthwave => theme::DarkStyle::Synthwave,
        DarkShade::Phosphor => theme::DarkStyle::Phosphor,
        DarkShade::Forest => theme::DarkStyle::Forest,
        DarkShade::Ember => theme::DarkStyle::Ember,
        DarkShade::Rose => theme::DarkStyle::Rose,
        DarkShade::Dragon => theme::DarkStyle::Dragon,
        DarkShade::Pergamino => theme::DarkStyle::Pergamino,
        DarkShade::NeoMirai => theme::DarkStyle::NeoMirai,
        DarkShade::Kanagawa => theme::DarkStyle::Kanagawa,
    }
}

/// The theme's light style for the setting.
pub(super) const fn light_style(shade: crate::settings::LightShade) -> theme::LightStyle {
    use crate::settings::LightShade;
    match shade {
        LightShade::Buzz => theme::LightStyle::Buzz,
        LightShade::Alba => theme::LightStyle::Alba,
        LightShade::Sandstone => theme::LightStyle::Sandstone,
        LightShade::Papel => theme::LightStyle::Papel,
        LightShade::Sepia => theme::LightStyle::Sepia,
        LightShade::Glaciar => theme::LightStyle::Glaciar,
        LightShade::Contraste => theme::LightStyle::Contraste,
    }
}

/// Applies light/dark mode and accent. Mode priority: ARKE_THEME, then settings, then system.
pub(crate) fn apply_theme(window: &mut Window, cx: &mut App) {
    let forced = std::env::var("ARKE_THEME")
        .ok()
        .and_then(|v| match v.as_str() {
            "light" => Some(false),
            "dark" => Some(true),
            _ => None,
        });
    let look = SettingsStore::global(cx).read(cx).settings.clone();
    let accent = chosen_accent(look.accent);
    let chosen = match look.theme {
        crate::settings::ThemeMode::Light => Some(false),
        crate::settings::ThemeMode::Dark => Some(true),
        crate::settings::ThemeMode::System => None,
    };
    // Run as another account than the desktop's, "System" is the desktop's (#1118).
    let dark = forced
        .or(chosen)
        .or_else(|| crate::platform::sys::desktop_user_light_theme().map(|light| !light))
        .unwrap_or_else(|| is_dark(window.appearance()));
    // First: whether there is a material depends on both, and the accent and tint are worked out
    // against the dark palette.
    if dark != theme::is_dark() {
        theme::set_dark(dark);
        window.refresh();
    }
    theme::set_dark_style(dark_style(look.dark_shade));
    theme::set_light_style(light_style(look.light_shade));
    theme::set_sidebar_collapsed(look.sidebar_collapsed);
    theme::set_accent(accent);
    crate::cursor::follow(look.pointer, window, cx);
    // The palette has the whole window: its frame and paper as they are, with no tint over them
    // and no Mica under them, which took its color away. What an older version or Arke saved of
    // those (`tint`, `material`) stays in the settings and changes nothing.
    theme::set_tint(None);
    theme::set_frame_paper(false);
    theme::set_white_paper(false);
    crate::prefs::apply(&look, cx);
    crate::system_look::set(look.file_icons == crate::settings::FileIcons::System, cx);
    theme::set_font(&look.font);
    theme::set_text_weight(look.font_weight);
    theme::set_text_size(look.text_size);
    theme::set_scale(look.ui_scale);
    theme::set_sidebar_base(look.sidebar_width);
    theme::set_density(look.density);
    theme::set_backdrop(look.background_image.clone().map(|path| {
        (
            path,
            f32::from(look.background_opacity.clamp(5, 100)) / 100.,
        )
    }));
    theme::set_mica(false);
    theme::set_acrylic(false);
    window.set_background_appearance(gpui::WindowBackgroundAppearance::Opaque);
    // The window's own edge, which Windows draws.
    if let Some(hwnd) = Explorer::owner_from(window) {
        crate::platform::sys::set_dark_frame(hwnd, dark);
    }
}

const fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

impl Workspace {
    /// Applies the configured mode and accent, and repaints everything if it differs from what this
    /// window last drew. The look is app-wide, so another window may have applied it first.
    pub(super) fn sync_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        apply_theme(window, cx);
        let look = theme::look();
        if look != self.look_seen {
            self.look_seen = look;
            crate::window_place::follow_scale(window, cx);
            window.refresh();
        }
    }
}
