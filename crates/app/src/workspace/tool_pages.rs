// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The pages of two tools in the window: renaming many items (`rename_page.rs`) and keeping
//! Downloads tidy (`tidy_page.rs`). Opening each in a tab, its title row, and what it asks of the
//! window.

use std::path::PathBuf;

use arke_core::rename_rules::Item;
use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, Subscription, WeakEntity, Window, div,
    prelude::*,
};

use super::Workspace;
use crate::assets::Icon;
use crate::explorer::Explorer;
use crate::rename_page::{RenamePage, RenamePageEvent};
use crate::shell::{KnownFolder, PlaceKind};
use crate::theme;
use crate::tidy_page::{TidyPage, TidyPageEvent};

pub(super) struct RenameView {
    view: Entity<RenamePage>,
    /// Tab that owns the page.
    pub(super) owner: super::pages::Owner,
    /// The pane the items were picked in, which renames them.
    source: WeakEntity<Explorer>,
    _events: Subscription,
}

pub(super) struct TidyView {
    view: Entity<TidyPage>,
    /// Tab that owns the page.
    pub(super) owner: super::pages::Owner,
    _events: Subscription,
}

impl Workspace {
    /// Whether the active tab shows the page that renames many.
    pub(super) fn rename_many_open(&self) -> bool {
        let page = self.pages.rename.as_ref();
        page.is_some_and(|p| self.shows(&p.owner))
    }

    /// Whether the active tab shows the page of the rules for Downloads.
    pub(super) fn tidy_open(&self) -> bool {
        let page = self.pages.tidy.as_ref();
        page.is_some_and(|p| self.shows(&p.owner))
    }

    /// Opens the page that renames what is selected in the active pane; with fewer than two items
    /// there is nothing it does better than the name's own box.
    pub(crate) fn open_rename_many(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_shown() {
            return;
        }
        let source = self.active_view().clone();
        let items = source.read(cx).items_to_rename();
        if items.len() < 2 {
            source.update(cx, |explorer, cx| {
                explorer.tell(t!("rename_many.pick").into_owned(), cx);
            });
            return;
        }
        self.rename_items(items, &source, window, cx);
    }

    fn rename_items(
        &mut self,
        items: Vec<Item>,
        source: &Entity<Explorer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One of these at a time: the one there is for other items goes.
        if let Some(old) = self.pages.rename.take()
            && let Some(ix) = self.tab_of(&old.owner)
            && ix != self.active
        {
            self.close_tab(ix, window, cx);
        }
        self.open_page_tab(window, cx);
        let services = self.services.clone();
        let view = cx.new(|cx| RenamePage::new(services, items, cx));
        let events = cx.subscribe_in(&view, window, Self::on_rename_page_event);
        self.pages.rename = Some(RenameView {
            view,
            owner: self.owner_here(true, cx),
            source: source.downgrade(),
            _events: events,
        });
        self.focus_active(window, cx);
        cx.notify();
    }

    fn on_rename_page_event(
        &mut self,
        _: &Entity<RenamePage>,
        event: &RenamePageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = self.pages.rename.as_ref().map(|page| page.source.clone());
        self.close_rename_many(window, cx);
        if let RenamePageEvent::Rename(items) = event {
            let source = source.and_then(|source| source.upgrade());
            let source = source.unwrap_or_else(|| self.active_view().clone());
            let items = items.clone();
            source.update(cx, |explorer, cx| explorer.rename_planned(items, cx));
        }
    }

    pub(super) fn close_rename_many(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename_many_open()
            && let Some(page) = self.pages.rename.take()
        {
            self.dismiss_page(&page.owner, window, cx);
        }
    }

    /// Opens the page of the rules for Downloads in a tab of its own, or goes to the tab that has
    /// it.
    pub(crate) fn open_tidy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.pages.tidy.as_ref().map(|p| p.owner.clone());
        if self.go_to_page(existing.as_ref(), window, cx) {
            self.focus_active(window, cx);
            return;
        }
        let folder = self.downloads(cx);
        self.open_page_tab(window, cx);
        let services = self.services.clone();
        let view = cx.new(|cx| TidyPage::new(services, folder, cx));
        let events = cx.subscribe_in(&view, window, Self::on_tidy_event);
        self.pages.tidy = Some(TidyView {
            view,
            owner: self.owner_here(true, cx),
            _events: events,
        });
        self.focus_active(window, cx);
        cx.notify();
    }

    /// The Downloads folder, where the user keeps it.
    fn downloads(&self, cx: &App) -> PathBuf {
        let explorer = self.active_view().read(cx);
        explorer
            .places()
            .iter()
            .find(|place| place.kind == PlaceKind::Folder(KnownFolder::Downloads))
            .map_or_else(
                || super::home().join("Downloads"),
                |place| place.path.clone(),
            )
    }

    fn on_tidy_event(
        &mut self,
        _: &Entity<TidyPage>,
        event: &TidyPageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use arke_core::takeover::Target;
        match event {
            TidyPageEvent::Close => self.close_tidy(window, cx),
            TidyPageEvent::Show(path) => {
                if let Some((folder, name)) = arke_core::path::folder_and_name(path) {
                    let select = vec![std::sync::Arc::from(name)];
                    self.open_external(Target::Folder(folder), select, window, cx);
                }
            }
        }
    }

    pub(super) fn close_tidy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tidy_open()
            && let Some(page) = self.pages.tidy.take()
        {
            self.dismiss_page(&page.owner, window, cx);
        }
    }

    /// The keyboard's place in the one of them the active tab shows.
    pub(super) fn tool_focus(&self, cx: &App) -> Option<gpui::FocusHandle> {
        if self.rename_many_open() {
            let page = self.pages.rename.as_ref();
            return page.map(|p| p.view.focus_handle(cx));
        }
        if self.tidy_open() {
            return self.pages.tidy.as_ref().map(|p| p.view.focus_handle(cx));
        }
        None
    }

    /// Called before paint: closes each once its tab is gone or has navigated elsewhere.
    pub(super) fn tools_follow_navigation(&mut self, cx: &App) {
        if let Some(page) = &self.pages.rename
            && !self.owner_alive(&page.owner, cx)
        {
            self.pages.rename = None;
        }
        if let Some(page) = &self.pages.tidy
            && !self.owner_alive(&page.owner, cx)
        {
            self.pages.tidy = None;
        }
    }

    /// The page for the content area, or `None` when the active tab shows neither.
    pub(super) fn render_tool_page(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, icon, view) = if self.rename_many_open() {
            let page = self.pages.rename.as_ref()?;
            let page = self.kept(&page.view).into_any_element();
            (t!("rename_many.title"), Icon::Rename, page)
        } else if self.tidy_open() {
            let page = self.pages.tidy.as_ref()?;
            let page = self.kept(&page.view).into_any_element();
            (t!("tidy.title"), Icon::KfDownload, page)
        } else {
            return None;
        };
        let top_bar = (!Self::tabs_in_title(cx)).then(|| {
            let middle = Self::page_title_middle(
                title.into_owned(),
                icon,
                None,
                ["tool-drag", "tool-drag-end"],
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
                .id("tool-page")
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
                        .child(view),
                )
                .into_any_element(),
        )
    }
}
