// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Space page in the window: opening it in a tab, its title row, and what it asks of the
//! window. The page itself is in `space.rs`.

use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, Subscription, Window, div, prelude::*,
};

use super::Workspace;
use crate::assets::Icon;
use crate::shell::PlaceKind;
use crate::space::{Place, SpaceEvent, SpacePage};
use crate::theme;

pub(super) struct SpaceView {
    view: Entity<SpacePage>,
    /// Tab that owns the page.
    pub(super) owner: super::pages::Owner,
    _events: Subscription,
}

impl Workspace {
    /// Whether the active tab shows the page.
    pub(super) fn space_open(&self) -> bool {
        let page = self.pages.space.as_ref();
        page.is_some_and(|p| self.shows(&p.owner))
    }

    /// Opens the page in a tab of its own, or goes to the tab that has it.
    pub(crate) fn open_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.pages.space.as_ref().map(|p| p.owner.clone());
        if self.go_to_page(existing.as_ref(), window, cx) {
            self.focus_active(window, cx);
            return;
        }
        let (places, cloud) = self.space_places(cx);
        self.open_page_tab(window, cx);
        let services = self.services.clone();
        let view = cx.new(|cx| SpacePage::new(services, places, cloud, std::env::temp_dir(), cx));
        let events = cx.subscribe_in(&view, window, Self::on_space_event);
        self.pages.space = Some(SpaceView {
            view,
            owner: self.owner_here(true, cx),
            _events: events,
        });
        self.focus_active(window, cx);
        cx.notify();
    }

    /// The page, going through the user's folder for the files that are there more than once.
    pub(crate) fn find_duplicates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_space(window, cx);
        if let Some(page) = &self.pages.space {
            page.view
                .clone()
                .update(cx, |page, cx| page.scan_for_copies(super::home(), cx));
        }
    }

    /// What the page offers to look at: the local drives, the user's folder and the folder shown;
    /// and the folders kept in the cloud.
    fn space_places(&self, cx: &App) -> (Vec<Place>, Vec<std::path::PathBuf>) {
        let here = self.current_dir(cx);
        let explorer = self.active_view().read(cx);
        let mut places = Vec::new();
        let mut cloud = Vec::new();
        for place in explorer.places() {
            match place.kind {
                PlaceKind::Drive {
                    remote: false,
                    space,
                } => places.push(Place {
                    label: place.label.clone(),
                    path: place.path.clone(),
                    icon: Icon::Drive,
                    space,
                }),
                PlaceKind::Cloud => cloud.push(place.path.clone()),
                _ => {}
            }
        }
        let folders = [
            (t!("space.user_folder"), super::home(), Icon::KfUser),
            (t!("space.this_folder"), here, Icon::Folder),
        ];
        for (label, path, icon) in folders {
            if !arke_core::site::off_disk(&path) && !places.iter().any(|p| p.path == path) {
                places.push(Place {
                    label: label.into_owned(),
                    path,
                    icon,
                    space: None,
                });
            }
        }
        (places, cloud)
    }

    pub(super) fn space_focus(&self, cx: &App) -> Option<gpui::FocusHandle> {
        self.pages.space.as_ref().map(|p| p.view.focus_handle(cx))
    }

    pub(super) fn close_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.space_open()
            && let Some(page) = self.pages.space.take()
        {
            self.dismiss_page(&page.owner, window, cx);
        }
    }

    fn on_space_event(
        &mut self,
        _: &Entity<SpacePage>,
        event: &SpaceEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use arke_core::takeover::Target;
        match event {
            SpaceEvent::Close => self.close_space(window, cx),
            SpaceEvent::Show(path) => {
                if let Some((folder, name)) = arke_core::path::folder_and_name(path) {
                    let select = vec![std::sync::Arc::from(name)];
                    self.open_external(Target::Folder(folder), select, window, cx);
                }
            }
            SpaceEvent::Open(path) => {
                self.open_external(Target::Folder(path.clone()), Vec::new(), window, cx);
            }
            SpaceEvent::Recycle(paths) => {
                let paths = paths.clone();
                self.active_view().clone().update(cx, |explorer, cx| {
                    explorer.delete_dropped(paths, true, window, cx);
                });
            }
            SpaceEvent::OpenBin => self.open_recycle(true, window, cx),
        }
    }

    /// Called before paint: closes the page once its tab is gone or has navigated elsewhere.
    pub(super) fn space_follow_navigation(&mut self, cx: &App) {
        if let Some(page) = &self.pages.space
            && !self.owner_alive(&page.owner, cx)
        {
            self.pages.space = None;
        }
    }

    /// The page for the content area, or `None` when the active tab doesn't show it.
    pub(super) fn render_space_page(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let page = self.pages.space.as_ref().filter(|p| self.shows(&p.owner))?;
        let top_bar = (!Self::tabs_in_title(cx)).then(|| {
            let middle = Self::page_title_middle(
                t!("space.title").into_owned(),
                Icon::Space,
                None,
                ["space-drag", "space-drag-end"],
                &cx.entity().downgrade(),
                window,
                cx,
            );
            div()
                .h(theme::h_bar())
                .flex_none()
                .flex()
                .items_center()
                .gap(theme::s_2())
                .pr(theme::s_8())
                .children(Self::page_lead(cx))
                .children(middle)
                .children(self.page_caption(window, cx))
        });
        Some(
            div()
                .id("space-page")
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .children(top_bar)
                .children(self.tab_strip_under_bar(window, cx))
                .child(
                    // Same paper surface as the file list.
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .mr(theme::paper_gap())
                        .mb(theme::paper_gap())
                        .rounded(theme::r_paper())
                        .bg(theme::paper())
                        .shadow(theme::elev_2())
                        .overflow_hidden()
                        .child(self.kept(&page.view)),
                )
                .into_any_element(),
        )
    }
}
