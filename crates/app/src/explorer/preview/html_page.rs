// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! An HTML file in the preview pane and Quick Look: as the page it is, or as its code, with a
//! switch over it that every pane and window follows.
//!
//! The code is what the preview reads anyway ([`PreviewBody::Text`]); the page is a picture of it
//! that the system draws beside that ([`crate::shell::Shell::render_html`]), without the network,
//! and without its scripts when it came from there. Until it is there, and where it can't be drawn, there is the
//! code.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use arke_core::site::off_disk;
use gpui::{
    AnyElement, App, ClickEvent, Context, MouseButton, Pixels, RenderImage, div, img, prelude::*,
    px, relative,
};

use super::super::{AppEvent, spawn_thread};
use super::pane::{PreviewPane, loading_skeleton};
use super::{Preview, PreviewBody};
use crate::a11y::A11yExt as _;
use crate::components::{Segmented, segment};
use crate::keynav::KeyStop as _;
use crate::theme;

/// The largest file drawn as a page.
const MAX_FILE: u64 = 8 * 1024 * 1024;
/// The widest a page is laid out in Quick Look: lines of text get no longer.
const LOOK_WIDE: f32 = 1100.;

/// A page's pictures, from top to bottom, each with its size.
struct Drawn {
    slices: Vec<(Arc<RenderImage>, u32, u32)>,
    /// Its room's width in device pixels: one that doesn't fit is wider.
    room: f32,
    /// It goes on below them.
    cut: bool,
}

/// The page of the HTML file on screen.
pub(super) struct HtmlPage {
    /// The read of the file it belongs to.
    generation: u64,
    /// The room it was asked for last in logical pixels, the window's scale and the zoom.
    room: ((f32, f32), f32, f32),
    /// A drawing is on its way, since then.
    pending: Option<Instant>,
    drawn: Option<Drawn>,
    failed: bool,
}

/// A page drawn, on its way to the UI thread.
pub(crate) struct HtmlDrawn {
    generation: u64,
    /// `None`: it can't be drawn.
    drawn: Option<Drawn>,
}

impl HtmlPage {
    /// Lets go of its pictures, from the GPU too.
    fn release(self, cx: &mut App) {
        release(self.drawn, cx);
    }
}

fn release(drawn: Option<Drawn>, cx: &mut App) {
    for (image, ..) in drawn.into_iter().flat_map(|d| d.slices) {
        crate::media::drop_image_later(image, cx);
    }
}

/// Whether the file is an HTML page by its name.
fn is_html(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["html", "htm", "xhtml"]
            .iter()
            .any(|kind| ext.eq_ignore_ascii_case(kind))
    })
}

impl PreviewPane {
    /// The file to draw as a page, when the item on screen is one that can be: on this computer,
    /// as its own files are read from beside it.
    fn html_file(&self) -> Option<PathBuf> {
        let Preview { path, entry, body } = self.preview.as_ref()?;
        let text = matches!(body, PreviewBody::Text { inner: None, .. });
        (text
            && is_html(path)
            && entry.size <= MAX_FILE
            && !off_disk(path)
            && !arke_core::fs::is_network_path(path)
            && self.services.shell.draws_html())
        .then(|| path.clone())
    }

    /// The page on screen, if it was not drawn in vain.
    fn html_now(&self) -> Option<&HtmlPage> {
        let page = self.previewer.html.as_ref()?;
        (page.generation == self.previewer.generation).then_some(page)
    }

    /// Whether the file on screen shows as a page, not as code.
    pub(super) fn shows_html(&self) -> bool {
        !crate::prefs::preview_html_code()
            && self.html_file().is_some()
            && !self.html_now().is_some_and(|page| page.failed)
    }

    /// The width a page is laid out in where the preview is, in logical pixels.
    fn html_width(&self) -> f32 {
        if self.props.look_open {
            let stage = f32::from(super::quick_look::look_stage(self.props.screen.0).width);
            if super::quick_look::look_is_full() {
                stage
            } else {
                stage.min(LOOK_WIDE)
            }
        } else {
            f32::from(self.pane_frame_w())
        }
    }

    /// The room a page is laid out for: that width, and as high as Quick Look is, so that one with
    /// little in it fills it too.
    fn html_room(&self) -> (f32, f32) {
        let high = if self.props.look_open {
            f32::from(super::quick_look::look_stage(self.props.screen.0).height)
        } else {
            800.
        };
        (self.html_width(), high)
    }

    /// Has the page drawn if it is to be shown and isn't, or is for a room of another width. The
    /// one there is stays up meanwhile.
    pub(super) fn sync_html(&mut self, cx: &mut Context<Self>) {
        let generation = self.previewer.generation;
        if self
            .previewer
            .html
            .as_ref()
            .is_some_and(|page| page.generation != generation)
            && let Some(old) = self.previewer.html.take()
        {
            old.release(cx);
        }
        if !self.shows_html() {
            return;
        }
        let room = (self.html_room(), self.props.screen.1, self.zoom_now());
        if let Some(page) = &self.previewer.html {
            // A little wider or narrower is drawn as it is; so is all while one is being made.
            let near = |one: f32, other: f32| (one - other).abs() <= other * 0.04;
            let same = near(page.room.0.0, room.0.0)
                && near(page.room.0.1, room.0.1)
                && (page.room.1 - room.1).abs() < f32::EPSILON
                && (page.room.2 - room.2).abs() < f32::EPSILON;
            if same || page.pending.is_some() {
                return;
            }
        }
        let Some(path) = self.html_file() else {
            return;
        };
        let page = self.previewer.html.get_or_insert_with(|| HtmlPage {
            generation,
            room,
            pending: None,
            drawn: None,
            failed: false,
        });
        page.room = room;
        page.pending = Some(Instant::now());
        let shell = Arc::clone(&self.services.shell);
        let tx = self.events_tx.clone();
        spawn_thread("html-preview", move || {
            let drawn = shell
                .render_html(&path, room.0, room.1, room.2)
                .inspect_err(|e| log::info!("page preview of {} failed: {e}", path.display()))
                .ok()
                .and_then(|page| {
                    let slices = page.slices.into_iter().map(|slice| {
                        let (width, height) = (slice.width, slice.height);
                        Some((crate::media::to_render_image(slice)?, width, height))
                    });
                    Some(Drawn {
                        slices: slices.collect::<Option<Vec<_>>>()?,
                        cut: page.cut,
                        room: room.0.0 * room.1,
                    })
                });
            let _ = tx.send(AppEvent::PreviewHtml(HtmlDrawn { generation, drawn }));
        });
    }

    /// A page came in, or could not be drawn.
    pub(in crate::explorer) fn handle_html(&mut self, page: HtmlDrawn, cx: &mut Context<Self>) {
        let generation = self.previewer.generation;
        let shown = self.previewer.html.as_mut();
        let Some(shown) = shown.filter(|_| page.generation == generation) else {
            release(page.drawn, cx);
            return;
        };
        shown.pending = None;
        // One that fails for another width leaves the one there is.
        if page.drawn.is_some() {
            let old = std::mem::replace(&mut shown.drawn, page.drawn);
            release(old, cx);
        } else {
            shown.failed = shown.drawn.is_none();
        }
        cx.notify();
    }

    /// The item goes, and the page with it.
    pub(super) fn drop_html(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.previewer.html.take() {
            page.release(cx);
        }
    }

    /// The page, scrolled with the pane or with Quick Look (`look`), `width` wide.
    pub(super) fn html_body(&self, look: bool, width: Pixels) -> AnyElement {
        let Some(page) = self.html_now() else {
            return div().into_any_element();
        };
        let Some(drawn) = &page.drawn else {
            return page
                .pending
                .map_or_else(|| div().into_any_element(), loading_skeleton);
        };
        let previewer = &self.previewer;
        let (scroll, bar, hbar) = if look {
            (
                &previewer.look_scroll,
                &previewer.look_scrollbar,
                &previewer.look_hscrollbar,
            )
        } else {
            (
                &previewer.scroll,
                &previewer.scrollbar,
                &previewer.hscrollbar,
            )
        };
        // Zoomed in, a page may not fit its room any more, and scrolls sideways.
        let widest = drawn.slices.iter().map(|(_, w, _)| *w).max();
        let wider = widest.map_or(1., |widest| widest as f32 / drawn.room.max(1.));
        let spills = self.zoom_now() > 1. && wider > 1.01;
        let width = if spills { width * wider } else { width };
        let slices = drawn.slices.iter().map(|(image, w, h)| {
            let high = width * (*h as f32 / (*w).max(1) as f32);
            img(Arc::clone(image)).flex_none().w(width).h(high)
        });
        let body = div()
            .id("preview-html")
            .debug_selector(|| "preview-html".to_owned())
            .size_full()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .map(|d| {
                if spills {
                    d.overflow_scroll().items_start()
                } else {
                    d.overflow_y_scroll().items_center()
                }
            })
            .children(slices)
            .when(drawn.cut, |d| {
                d.child(
                    div()
                        .flex_none()
                        .p(theme::s_12())
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(t!("preview.html_cut").into_owned()),
                )
            });
        Self::with_preview_scrollbars(body.into_any_element(), scroll, bar, spills.then_some(hbar))
    }

    /// The width of the page in Quick Look.
    pub(super) fn html_look_width(&self) -> Pixels {
        px(self.html_width())
    }

    /// The switch between the page and its code, over `body`; `body` alone for any other file.
    pub(super) fn with_html_switch(&self, body: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        if self.html_file().is_none() {
            return body;
        }
        let code = !self.shows_html();
        // Nothing to switch to: said instead, for whoever wonders why there is code.
        let failed = self.html_now().is_some_and(|page| page.failed);
        let choice = |id: &'static str, label: String, on: bool, to: bool| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .a11y_lazy(gpui::Role::RadioButton, || label.clone())
                .aria_toggled(crate::a11y::toggled(on))
                .key_stop()
                .h(theme::h_ctl_sm())
                .px(theme::s_8())
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(theme::fs_12())
                .whitespace_nowrap()
                .map(|d| segment(d, on, theme::text_muted()))
                .child(label)
                // A click leaves the keyboard with the files.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.previewer.scroll.set_offset(gpui::Point::default());
                    this.previewer
                        .look_scroll
                        .set_offset(gpui::Point::default());
                    show_html_code(to, cx);
                }))
        };
        let switch = if failed {
            div()
                .px(theme::s_8())
                .py(theme::s_4())
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(t!("preview.html_failed").into_owned())
                .into_any_element()
        } else {
            Segmented::new()
                .child(choice(
                    "preview-html-page",
                    t!("preview.html_page").into_owned(),
                    !code,
                    false,
                ))
                .child(choice(
                    "preview-html-code",
                    t!("preview.html_code").into_owned(),
                    code,
                    true,
                ))
                .into_any_element()
        };
        div()
            .relative()
            .size_full()
            .child(body)
            .child(
                div()
                    .absolute()
                    .top(theme::s_8())
                    // Clear of the scrollbar.
                    .right(theme::s_16())
                    .max_w(relative(0.9))
                    .occlude()
                    .rounded(theme::r_8())
                    .bg(theme::overlay())
                    .shadow(theme::elev_float())
                    .child(switch),
            )
            .into_any_element()
    }
}

/// Shows HTML files as their code, or as pages; kept in the settings, so every pane and window
/// follows, and the next start too.
fn show_html_code(code: bool, cx: &mut App) {
    crate::prefs::set_preview_html_code(code, cx);
    crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
        store.update(|st| st.preview_html_code = code, cx);
    });
}
