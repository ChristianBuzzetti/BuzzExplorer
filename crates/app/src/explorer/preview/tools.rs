// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Zooming in the preview pane, as Quick Look does (`zoom.rs`): Ctrl and the wheel over the
//! preview, or the bar in its corner. Text, documents and web pages keep it from file to file, a
//! picture has its own.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, DispatchPhase, MouseButton, Pixels, Point,
    ScrollEvent, Window, canvas, div, img, prelude::*, px,
};

use super::pane::PreviewPane;
use super::zoom::{DOC_ZOOM_NORMAL, DOC_ZOOMS, shown_rect, wheel_notches};
use super::{Preview, PreviewBody};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::theme;

/// A picture's zooms, of the size it fits the frame at; the first is that.
const PICTURE_ZOOMS: [f32; 8] = [1., 1.25, 1.5, 2., 3., 4., 6., 8.];

pub(super) struct PaneZoom {
    /// Step in [`DOC_ZOOMS`].
    doc: usize,
    /// The picture zoomed, and its step in [`PICTURE_ZOOMS`].
    picture: Option<(PathBuf, usize)>,
    /// Turns of the wheel that aren't a step yet.
    wheel: f32,
}

impl Default for PaneZoom {
    fn default() -> Self {
        Self {
            doc: DOC_ZOOM_NORMAL,
            picture: None,
            wheel: 0.,
        }
    }
}

impl PreviewPane {
    /// The zoom of what is on screen where it is drawn: in the pane or in Quick Look.
    pub(super) fn zoom_now(&self) -> f32 {
        if self.props.look_open {
            self.doc_zoom()
        } else {
            self.pane_zoom()
        }
    }

    /// What the pane zooms: pictures and what is read.
    fn zooms(preview: &Preview) -> bool {
        matches!(
            preview.body,
            PreviewBody::Image { .. }
                | PreviewBody::Markdown(_)
                | PreviewBody::Document(_)
                | PreviewBody::Text { .. }
        )
    }

    fn picture_step(&self) -> Option<usize> {
        let preview = self.preview.as_ref()?;
        matches!(preview.body, PreviewBody::Image { .. }).then(|| {
            let zoom = self.previewer.pane_zoom.picture.as_ref();
            zoom.filter(|(path, _)| *path == preview.path)
                .map_or(0, |(_, step)| *step)
        })
    }

    pub(crate) fn pane_zoom(&self) -> f32 {
        self.picture_step().map_or_else(
            || DOC_ZOOMS[self.previewer.pane_zoom.doc.min(DOC_ZOOMS.len() - 1)],
            |step| PICTURE_ZOOMS[step.min(PICTURE_ZOOMS.len() - 1)],
        )
    }

    /// Zooms `steps` in (or out), or back to normal (`None`).
    pub(crate) fn step_pane_zoom(&mut self, steps: Option<isize>, cx: &mut Context<Self>) {
        let step = |now: usize, normal: usize, count: usize| {
            steps.map_or(normal, |by| now.saturating_add_signed(by).min(count - 1))
        };
        if let (Some(now), Some(preview)) = (self.picture_step(), &self.preview) {
            let next = step(now, 0, PICTURE_ZOOMS.len());
            self.previewer.pane_zoom.picture = Some((preview.path.clone(), next));
            if next == 0 {
                self.previewer.scroll.set_offset(Point::default());
            }
        } else {
            let now = self.previewer.pane_zoom.doc;
            self.previewer.pane_zoom.doc = step(now, DOC_ZOOM_NORMAL, DOC_ZOOMS.len());
        }
        cx.notify();
    }

    fn turn_pane_zoom(&mut self, notches: f32, cx: &mut Context<Self>) -> bool {
        if self.props.look_open || !self.preview.as_ref().is_some_and(Self::zooms) {
            return false;
        }
        let wheel = &mut self.previewer.pane_zoom.wheel;
        *wheel += notches;
        let whole = wheel.trunc();
        if whole != 0. {
            *wheel -= whole;
            #[expect(clippy::cast_possible_truncation, reason = "a few steps")]
            self.step_pane_zoom(Some(whole.clamp(-16., 16.) as isize), cx);
        }
        true
    }

    /// The preview at another size than its own; `None` at that, or if it has no other.
    pub(super) fn zoomed_body(
        &self,
        preview: &Preview,
        frame: gpui::Size<Pixels>,
        window: &Window,
    ) -> Option<AnyElement> {
        let zoom = self.pane_zoom();
        if (zoom - 1.).abs() < f32::EPSILON {
            return None;
        }
        let (scroll, select) = (&self.previewer.scroll, &self.previewer.pane_select);
        match &preview.body {
            PreviewBody::Image {
                image,
                width,
                height,
                ..
            } => {
                let area = Bounds::new(Point::default(), frame);
                let fit = shown_rect(area, *width, *height, window.scale_factor()).size;
                let (wide, high) = (fit.width * zoom, fit.height * zoom);
                let picture = img(Arc::clone(image)).flex_none().w(wide).h(high);
                Some(
                    div()
                        .id("preview-zoomed")
                        .debug_selector(|| "preview-zoomed".to_owned())
                        .size_full()
                        .overflow_scroll()
                        .track_scroll(scroll)
                        .child(
                            div()
                                .w(wide.max(frame.width))
                                .h(high.max(frame.height))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(picture),
                        )
                        .into_any_element(),
                )
            }
            PreviewBody::Text { doc, .. } => Some(super::text::code_view(
                doc,
                Some(zoom),
                !Self::is_table_text(preview),
                scroll,
                select,
            )),
            PreviewBody::Markdown(view) => Some(super::markdown_view::markdown(
                view,
                Some(zoom),
                scroll,
                select,
            )),
            PreviewBody::Document(doc) => {
                Some(super::office::document_at(doc, Some(zoom), scroll, select))
            }
            _ => None,
        }
    }

    /// The bar in the corner of the pane's frame, and Ctrl with the wheel over all of it. It
    /// shows while the pointer is on the preview, and while that is zoomed.
    pub(super) fn pane_zoom_bar(
        &self,
        preview: &Preview,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !Self::zooms(preview) {
            return None;
        }
        let zoom = self.pane_zoom();
        let zoomed = (zoom - 1.).abs() > f32::EPSILON;
        let bar = Self::zoom_buttons(
            ["pane-zoom-out", "pane-zoom", "pane-zoom-in"],
            zoom,
            |this, steps, _, cx| this.step_pane_zoom(steps, cx),
            cx,
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .group("pane-zoom")
                .child(Self::pane_wheel(cx))
                .child(
                    div()
                        .id("pane-zoom-bar")
                        .debug_selector(|| "pane-zoom-bar".to_owned())
                        .absolute()
                        .bottom(theme::s_8())
                        // Clear of the scrollbar.
                        .right(theme::s_16())
                        .occlude()
                        .p(theme::s_2())
                        .rounded(theme::r_8())
                        .bg(theme::overlay())
                        .shadow(theme::elev_float())
                        .when(!zoomed, |d| {
                            d.opacity(0.)
                                .group_hover("pane-zoom", |s| s.opacity(1.))
                                .hover(|s| s.opacity(1.))
                        })
                        .child(bar),
                )
                .into_any_element(),
        )
    }

    /// Less, how much (back to normal), more.
    fn zoom_buttons(
        [out, reset, more]: [&'static str; 3],
        zoom: f32,
        step: fn(&mut Self, Option<isize>, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        use crate::workspace::TooltipBelowExt as _;
        let button = |id, icon, tip: String, steps, cx: &mut Context<Self>| {
            super::pane::quiet_button(
                id,
                icon,
                true,
                tip,
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    step(this, Some(steps), window, cx);
                }),
            )
            .into_any_element()
        };
        let tip = gpui::SharedString::from(t!("preview.doc_zoom_tip").into_owned());
        div()
            .flex()
            .items_center()
            // A click leaves the keyboard with the files.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(button(
                out,
                Icon::Minus,
                t!("preview.zoom_out").into_owned(),
                -1,
                cx,
            ))
            .child(
                div()
                    .id(reset)
                    .debug_selector(move || reset.to_owned())
                    .a11y_button(tip.clone())
                    .min_w(theme::scaled_px(44.))
                    .h(theme::h_ctl_sm())
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::r_4())
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::wash_strong()).text_color(theme::text()))
                    .tooltip_below(tip)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        step(this, None, window, cx);
                    }))
                    .child(format!("{:.0}%", zoom * 100.)),
            )
            .child(button(
                more,
                Icon::Plus,
                t!("preview.zoom_in").into_owned(),
                1,
                cx,
            ))
    }

    /// Quick Look's own, in its title bar, for what its zoom does something to.
    pub(super) fn look_zoom_buttons(
        &self,
        preview: &Preview,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let zoom = match &preview.body {
            PreviewBody::Image { .. } if self.previewer.zoom.on => self.previewer.zoom.scale,
            PreviewBody::Image { .. } => 1.,
            PreviewBody::Text { .. } | PreviewBody::Markdown(_) | PreviewBody::Document(_) => {
                self.doc_zoom()
            }
            _ => return None,
        };
        let step =
            |this: &mut Self, steps: Option<isize>, window: &mut Window, cx: &mut Context<Self>| {
                let steps = steps.and_then(|by| i32::try_from(by).ok());
                this.look_zoom_key(steps, window, cx);
            };
        let ids = ["ql-zoom-out", "ql-zoom-reset", "ql-zoom-in"];
        Some(Self::zoom_buttons(ids, zoom, step, cx).into_any_element())
    }

    fn pane_wheel(cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || !e.modifiers.control
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    let line = theme::scaled_px(20.);
                    let notches = wheel_notches(e.delta.pixel_delta(line).y, line);
                    if this.update(cx, |this, cx| this.turn_pane_zoom(notches, cx)) {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .into_any_element()
    }
}
