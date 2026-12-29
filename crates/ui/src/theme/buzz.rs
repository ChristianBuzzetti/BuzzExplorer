// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! BuzzAgent's palettes (added by `BuzzExplorer`, 2026-12-28). A few inks, papers and signals are a
//! shade off the originals, where the file list needs more contrast than a chat does.

use super::{DARK, DarkShade, LIGHT, Palette, hex};

/// Midnight.
pub(super) const MIDNIGHT: Palette = Palette {
    ground: hex(0x04070f),
    surface: hex(0x0b1628),
    overlay: hex(0x101e35),
    ink: hex(0xe8f0fe),
    signal: hex(0x00e5ff),
    danger: hex(0xf45c76),
    danger_surface: hex(0x3e1f34),
    synced: hex(0x10b981),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.08,
    a_selected: 0.16,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Cosmos.
pub(super) const COSMOS: Palette = Palette {
    ground: hex(0x0a0c10),
    surface: hex(0x12161d),
    overlay: hex(0x171c25),
    ink: hex(0xe6e9ef),
    signal: hex(0x5b8cff),
    danger: hex(0xf06875),
    danger_surface: hex(0x43242c),
    synced: hex(0x2ecc8f),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.12,
    a_selected: 0.24,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Stellar.
pub(super) const STELLAR: Palette = Palette {
    ground: hex(0x060a1a),
    surface: hex(0x141938),
    overlay: hex(0x1a2046),
    ink: hex(0xe0e7ff),
    signal: hex(0x4da6ff),
    danger: hex(0xfb7185),
    danger_surface: hex(0x422b47),
    synced: hex(0x4ade80),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.10,
    a_selected: 0.205,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Abyss.
pub(super) const ABYSS: Palette = Palette {
    ground: hex(0x000000),
    surface: hex(0x0a0b0f),
    overlay: hex(0x101218),
    ink: hex(0xe8f0fe),
    signal: hex(0x00e5ff),
    danger: hex(0xf44b67),
    danger_surface: hex(0x3d1620),
    synced: hex(0x10b981),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.10,
    a_selected: 0.18,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Teal.
pub(super) const TEAL: Palette = Palette {
    ground: hex(0x0a1413),
    surface: hex(0x132423),
    overlay: hex(0x1a302d),
    ink: hex(0xe6f1ef),
    signal: hex(0x2dd4bf),
    danger: hex(0xf46e86),
    danger_surface: hex(0x452a30),
    synced: hex(0x34d399),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.08,
    a_selected: 0.17,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Nord.
pub(super) const NORD: Palette = Palette {
    ground: hex(0x20242e),
    surface: hex(0x2c303c),
    overlay: hex(0x3b4252),
    ink: hex(0xf7f7f7),
    signal: hex(0x88c0d0),
    danger: hex(0xd4969c),
    danger_surface: hex(0x453844),
    synced: hex(0xa3be8c),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.08,
    a_selected: 0.175,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Dracula.
pub(super) const DRACULA: Palette = Palette {
    ground: hex(0x1a1b23),
    surface: hex(0x282a36),
    overlay: hex(0x343746),
    ink: hex(0xf8f8f2),
    signal: hex(0xbd93f9),
    danger: hex(0xff8282),
    danger_surface: hex(0x55333d),
    synced: hex(0x50fa7b),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.09,
    a_selected: 0.20,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Catppuccin.
pub(super) const CATPPUCCIN: Palette = Palette {
    ground: hex(0x11111b),
    surface: hex(0x1e1e2e),
    overlay: hex(0x313244),
    ink: hex(0xd3daf6),
    signal: hex(0xcba6f7),
    danger: hex(0xf38ba8),
    danger_surface: hex(0x2f2738),
    synced: hex(0xa6e3a1),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.59,
    a_disabled: 0.34,
    a_signal_wash: 0.085,
    a_selected: 0.175,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Synthwave.
pub(super) const SYNTHWAVE: Palette = Palette {
    ground: hex(0x140a2b),
    surface: hex(0x221145),
    overlay: hex(0x2d1857),
    ink: hex(0xf5e6ff),
    signal: hex(0xff2e97),
    danger: hex(0xfe666f),
    danger_surface: hex(0x521c47),
    synced: hex(0x72f1b8),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.14,
    a_selected: 0.275,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Phosphor.
pub(super) const PHOSPHOR: Palette = Palette {
    ground: hex(0x020803),
    surface: hex(0x06180d),
    overlay: hex(0x0a2113),
    ink: hex(0xc8ffd4),
    signal: hex(0x39ff14),
    danger: hex(0xff5d5d),
    danger_surface: hex(0x3d271f),
    synced: hex(0x39ff14),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.075,
    a_selected: 0.15,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Forest.
pub(super) const FOREST: Palette = Palette {
    ground: hex(0x0a140e),
    surface: hex(0x122318),
    overlay: hex(0x182f20),
    ink: hex(0xe6f2e6),
    signal: hex(0x6ee787),
    danger: hex(0xe6828a),
    danger_surface: hex(0x40342e),
    synced: hex(0x6ee787),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.075,
    a_selected: 0.15,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Ember.
pub(super) const EMBER: Palette = Palette {
    ground: hex(0x140a06),
    surface: hex(0x23150c),
    overlay: hex(0x2e1c11),
    ink: hex(0xf7e8d8),
    signal: hex(0xff7a3d),
    danger: hex(0xff6a63),
    danger_surface: hex(0x53251c),
    synced: hex(0xb5c46b),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.105,
    a_selected: 0.21,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Rose.
pub(super) const ROSE: Palette = Palette {
    ground: hex(0x16131f),
    surface: hex(0x1f1d2e),
    overlay: hex(0x26233a),
    ink: hex(0xe0def4),
    signal: hex(0xeb6f92),
    danger: hex(0xeb6f92),
    danger_surface: hex(0x3a283b),
    synced: hex(0x56949f),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.11,
    a_selected: 0.23,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Dragon.
pub(super) const DRAGON: Palette = Palette {
    ground: hex(0x12120f),
    surface: hex(0x181616),
    overlay: hex(0x1d1c19),
    ink: hex(0xcbcfcb),
    signal: hex(0xc0a36e),
    danger: hex(0xcf696b),
    danger_surface: hex(0x2e1b1c),
    synced: hex(0x87a987),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.78,
    a_subtle: 0.59,
    a_disabled: 0.34,
    a_signal_wash: 0.10,
    a_selected: 0.20,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Pergamino.
pub(super) const PERGAMINO: Palette = Palette {
    ground: hex(0x0f1513),
    surface: hex(0x121917),
    overlay: hex(0x17201d),
    ink: hex(0xf1e7cf),
    signal: hex(0xcb6a3e),
    danger: hex(0xf45f79),
    danger_surface: hex(0x442127),
    synced: hex(0x10b981),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.14,
    a_selected: 0.275,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Neo Mirai.
pub(super) const NEOMIRAI: Palette = Palette {
    ground: hex(0x0b0f14),
    surface: hex(0x101720),
    overlay: hex(0x16202c),
    ink: hex(0xf7f4ef),
    signal: hex(0xcb6a3e),
    danger: hex(0xd97969),
    danger_surface: hex(0x3b282b),
    synced: hex(0x86b58a),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.145,
    a_selected: 0.28,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Kanagawa.
pub(super) const KANAGAWA: Palette = Palette {
    ground: hex(0x16161d),
    surface: hex(0x1f1f28),
    overlay: hex(0x2a2a37),
    ink: hex(0xe0dbc2),
    signal: hex(0x7e9cd8),
    danger: hex(0xd4787a),
    danger_surface: hex(0x39242c),
    synced: hex(0x98bb6c),
    diff_unique: hex(0x60cdff),
    diff_changed: hex(0xf2c661),
    on_signal: hex(0x0b0f14),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_signal_wash: 0.10,
    a_selected: 0.21,
    a_fill_disabled: 0.10,
    ..DARK
};

/// Alba.
pub(super) const ALBA: Palette = Palette {
    ground: hex(0xe8eaee),
    surface: hex(0xf7f8fa),
    overlay: hex(0xfcfcfd),
    ink: hex(0x1e2430),
    signal: hex(0x0e708a),
    danger: hex(0xaf251d),
    danger_surface: hex(0xeecfce),
    synced: hex(0x15794a),
    diff_unique: hex(0x0a5aa4),
    diff_changed: hex(0x875000),
    on_signal: hex(0xffffff),
    a_muted: 0.81,
    a_subtle: 0.67,
    a_disabled: 0.36,
    a_signal_wash: 0.09,
    a_selected: 0.11,
    a_fill_disabled: 0.12,
    ..LIGHT
};

/// Sandstone.
pub(super) const SANDSTONE: Palette = Palette {
    ground: hex(0xf4eee3),
    surface: hex(0xfbf6ec),
    overlay: hex(0xfbf6ec),
    ink: hex(0x3a3026),
    signal: hex(0xa25633),
    danger: hex(0xb0413b),
    danger_surface: hex(0xf5e1e0),
    synced: hex(0x4c7743),
    diff_unique: hex(0x0a5aa4),
    diff_changed: hex(0x875000),
    on_signal: hex(0xffffff),
    a_muted: 0.86,
    a_subtle: 0.71,
    a_disabled: 0.39,
    a_signal_wash: 0.095,
    a_selected: 0.115,
    a_fill_disabled: 0.12,
    ..LIGHT
};

/// Papel.
pub(super) const PAPEL: Palette = Palette {
    ground: hex(0xecebe7),
    surface: hex(0xfafaf8),
    overlay: hex(0xffffff),
    ink: hex(0x22252b),
    signal: hex(0x1f4fa3),
    danger: hex(0xaf251d),
    danger_surface: hex(0xeecfce),
    synced: hex(0x2e6b3a),
    diff_unique: hex(0x0a5aa4),
    diff_changed: hex(0x875000),
    on_signal: hex(0xffffff),
    a_muted: 0.81,
    a_subtle: 0.67,
    a_disabled: 0.36,
    a_signal_wash: 0.08,
    a_selected: 0.10,
    a_fill_disabled: 0.12,
    ..LIGHT
};

/// Sepia.
pub(super) const SEPIA: Palette = Palette {
    ground: hex(0xeadcc0),
    surface: hex(0xf5ead3),
    overlay: hex(0xfaf1de),
    ink: hex(0x3b2a1a),
    signal: hex(0x9c4421),
    danger: hex(0xa8231c),
    danger_surface: hex(0xf0dad8),
    synced: hex(0x4f6a24),
    diff_unique: hex(0x0a5aa4),
    diff_changed: hex(0x875000),
    on_signal: hex(0xffffff),
    a_muted: 0.88,
    a_subtle: 0.72,
    a_disabled: 0.39,
    a_signal_wash: 0.09,
    a_selected: 0.11,
    a_fill_disabled: 0.12,
    ..LIGHT
};

/// Glaciar.
pub(super) const GLACIAR: Palette = Palette {
    ground: hex(0xe3ebf2),
    surface: hex(0xf4f8fb),
    overlay: hex(0xfbfdfe),
    ink: hex(0x142433),
    signal: hex(0x2b5d86),
    danger: hex(0xb02231),
    danger_surface: hex(0xeecfd2),
    synced: hex(0x0f6e5c),
    diff_unique: hex(0x0a5aa4),
    diff_changed: hex(0x875000),
    on_signal: hex(0xffffff),
    a_muted: 0.80,
    a_subtle: 0.66,
    a_disabled: 0.36,
    a_signal_wash: 0.085,
    a_selected: 0.105,
    a_fill_disabled: 0.12,
    ..LIGHT
};

/// Contraste.
pub(super) const CONTRASTE: Palette = Palette {
    ground: hex(0xf0f0f0),
    surface: hex(0xffffff),
    overlay: hex(0xffffff),
    ink: hex(0x000000),
    signal: hex(0x0b3d91),
    danger: hex(0xa00000),
    danger_surface: hex(0xeac7c7),
    synced: hex(0x0d5c1e),
    diff_unique: hex(0x0a5aa4),
    diff_changed: hex(0x875000),
    on_signal: hex(0xffffff),
    a_muted: 0.78,
    a_subtle: 0.63,
    a_disabled: 0.36,
    a_signal_wash: 0.075,
    a_selected: 0.09,
    a_fill_disabled: 0.12,
    ..LIGHT
};

pub(super) const MIDNIGHT_SHADE: DarkShade = DarkShade {
    mica_paper: 0x121d2e,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const COSMOS_SHADE: DarkShade = DarkShade {
    mica_paper: 0x191d24,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const STELLAR_SHADE: DarkShade = DarkShade {
    mica_paper: 0x1b203e,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const ABYSS_SHADE: DarkShade = DarkShade {
    mica_paper: 0x111216,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const TEAL_SHADE: DarkShade = DarkShade {
    mica_paper: 0x1a2b2a,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const NORD_SHADE: DarkShade = DarkShade {
    mica_paper: 0x323642,
    frame_over_mica: 0.5,
    selection: 0.08,
};
pub(super) const DRACULA_SHADE: DarkShade = DarkShade {
    mica_paper: 0x2e303c,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const CATPPUCCIN_SHADE: DarkShade = DarkShade {
    mica_paper: 0x252534,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const SYNTHWAVE_SHADE: DarkShade = DarkShade {
    mica_paper: 0x29184b,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const PHOSPHOR_SHADE: DarkShade = DarkShade {
    mica_paper: 0x0d1f14,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const FOREST_SHADE: DarkShade = DarkShade {
    mica_paper: 0x192a1f,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const EMBER_SHADE: DarkShade = DarkShade {
    mica_paper: 0x2a1c13,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const ROSE_SHADE: DarkShade = DarkShade {
    mica_paper: 0x262434,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const DRAGON_SHADE: DarkShade = DarkShade {
    mica_paper: 0x1f1d1d,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const PERGAMINO_SHADE: DarkShade = DarkShade {
    mica_paper: 0x19201e,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const NEOMIRAI_SHADE: DarkShade = DarkShade {
    mica_paper: 0x171e27,
    frame_over_mica: 0.5,
    selection: 0.11,
};
pub(super) const KANAGAWA_SHADE: DarkShade = DarkShade {
    mica_paper: 0x26262e,
    frame_over_mica: 0.5,
    selection: 0.11,
};
