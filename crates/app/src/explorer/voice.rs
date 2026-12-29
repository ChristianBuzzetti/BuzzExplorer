// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What the voice panel asks of the files shown. Nothing here changes one, or opens one with its
//! program.

use std::path::{Path, PathBuf};

use arke_core::index_query::{self as iq, TypeFilter};
use gpui::{Context, Window};

use super::scope::Scope;
use super::{Explorer, GoBack, GoForward, GoUp, SelectAll};

/// Items whose names can be said: the first of a longer list.
const NAMED: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Order {
    Back,
    Forward,
    Up,
    SelectAll,
    SelectNone,
    Look,
    CloseLook,
    Next,
    Previous,
    /// The files of a type, in this folder and those in it.
    Find(TypeFilter),
    /// The whole folder again.
    EndSearch,
}

impl Explorer {
    /// The items that can be asked for by name, and whether each is a folder.
    pub(crate) fn said_items(&self) -> Vec<(PathBuf, bool)> {
        (0..self.list_len().min(NAMED))
            .filter_map(|ix| self.path_at(ix))
            .collect()
    }

    /// Changes when [`Self::said_items`] may have.
    pub(crate) fn said_key(&self) -> (Option<PathBuf>, bool, usize) {
        let folder = self.display_path().map(Path::to_path_buf);
        (folder, self.search.mode, self.list_len())
    }

    /// Selects the item at `path`, with Quick Look open on it if `look`. `false`: it is gone.
    pub(crate) fn show_said(&mut self, path: &Path, look: bool, cx: &mut Context<Self>) -> bool {
        let found = (0..self.list_len()).find(|ix| self.path_at(*ix).is_some_and(|p| p.0 == path));
        let Some(ix) = found else {
            return false;
        };
        self.select_index(ix, cx);
        if look && !self.quick_look.open {
            self.toggle_quick_look(cx);
        }
        true
    }

    pub(crate) fn obey(&mut self, order: Order, window: &mut Window, cx: &mut Context<Self>) {
        match order {
            Order::Back => self.go_back(&GoBack, window, cx),
            Order::Forward => self.go_forward(&GoForward, window, cx),
            Order::Up => self.go_up(&GoUp, window, cx),
            Order::SelectAll => {
                self.close_quick_look(cx);
                self.select_all(&SelectAll, window, cx);
            }
            Order::SelectNone => {
                self.selection.clear();
                self.search_pick.selection.clear();
                cx.notify();
            }
            Order::Look => {
                if self.current_cursor().is_none() {
                    self.select_index(0, cx);
                }
                if !self.quick_look.open && self.list_len() > 0 {
                    self.toggle_quick_look(cx);
                }
            }
            Order::CloseLook => self.close_quick_look(cx),
            Order::Next => {
                let next = self.current_cursor().map_or(0, |ix| ix + 1);
                self.select_index(next, cx);
            }
            Order::Previous => {
                let previous = self.current_cursor().map_or(0, |ix| ix.saturating_sub(1));
                self.select_index(previous, cx);
            }
            Order::Find(kind) => {
                self.close_quick_look(cx);
                self.reset_filter(cx);
                let text = format!("type:{}", kind.keyword());
                let (terms, rest) = iq::take_conditions(&text, false);
                self.query = iq::join_conditions(&terms, &rest);
                self.filter_terms = terms;
                self.set_scope(Scope::Subfolders, cx);
                cx.notify();
            }
            Order::EndSearch => {
                self.close_quick_look(cx);
                self.reset_filter(cx);
                cx.notify();
            }
        }
    }
}
