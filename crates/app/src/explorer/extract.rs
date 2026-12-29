// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "Extract text": all the text of the files selected goes to the clipboard. Documents and text
//! files are read by [`arke_core::extract`]; what is in pictures and scanned pages, by the system.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arke_core::extract::{Failure, Source, source, text_of};
use gpui::{Context, Window};

use super::{AppEvent, Explorer, spawn_thread};
use crate::shell::{Shell, ShellError};

/// Pages of a scanned PDF read at most; each takes about a second.
const PAGES: u32 = 100;
/// How large such a page is drawn to be read.
const PAGE_SIDE: u32 = 2600;

/// Whether "Extract text" has something to do with `items`.
pub(crate) fn has_text(items: &[(PathBuf, bool)]) -> bool {
    !items.is_empty()
        && items.iter().all(|(path, folder)| {
            !folder
                && !arke_core::site::off_disk(path)
                && source(&arke_core::path::shown_name(path)).is_some()
        })
}

/// The text of `path`, or why there is none.
fn read(shell: &dyn Shell, path: &Path) -> Result<String, String> {
    let ansi = |bytes: &[u8]| shell.decode_ansi(bytes);
    let text = text_of(path, &ansi).map_err(|failure| match failure {
        Failure::TooLarge => t!("extract.too_large").into_owned(),
        Failure::Unreadable => t!("extract.unreadable").into_owned(),
        Failure::Io(e) => e.to_string(),
    })?;
    let kind = source(&arke_core::path::shown_name(path));
    if matches!(kind, Some(Source::Html)) && !arke_core::fs::is_network_path(path) {
        // Many a page is made by its scripts, and the file itself says next to nothing.
        match shell.html_text(path) {
            Ok(made) if made.trim().len() > text.trim().len() => return Ok(made),
            Ok(_) | Err(ShellError::Unsupported) => {}
            Err(e) => log::info!("page text of {} not made: {e}", path.display()),
        }
    }
    if !text.trim().is_empty() {
        return Ok(text);
    }
    let seen = match kind {
        Some(Source::Picture) => shell.read_picture_file(path),
        Some(Source::Pdf) => read_pages(shell, path),
        _ => Ok(String::new()),
    };
    match seen {
        Ok(text) if text.trim().is_empty() => Err(t!("extract.none").into_owned()),
        Ok(text) => Ok(text),
        Err(ShellError::Unsupported) => Err(t!("extract.no_reader").into_owned()),
        Err(e) => Err(e.to_string()),
    }
}

fn read_pages(shell: &dyn Shell, path: &Path) -> Result<String, ShellError> {
    let mut pages = Vec::new();
    let mut count = 1;
    let mut page = 0;
    while page < count {
        let drawn = shell.render_pdf(path, page, (PAGE_SIDE, PAGE_SIDE))?;
        count = drawn.pages.min(PAGES);
        pages.push(shell.read_picture(&drawn.image)?);
        page += 1;
    }
    Ok(pages.join("\n\n"))
}

/// The texts of `files` one after another, each under its file's name when there are several, and
/// the first reason why one is missing.
fn read_all(shell: &dyn Shell, files: &[PathBuf]) -> (String, Option<String>) {
    let mut all = String::new();
    let mut missing = None;
    for path in files {
        match read(shell, path) {
            Ok(text) if files.len() == 1 => all = text,
            Ok(text) => {
                if !all.is_empty() {
                    all.push_str("\r\n\r\n");
                }
                let name = arke_core::path::shown_name(path);
                all.extend(["── ", &name, " ──\r\n", text.trim_end()]);
            }
            Err(why) => {
                let name = arke_core::path::shown_name(path);
                log::info!("no text from {}: {why}", path.display());
                missing.get_or_insert_with(|| {
                    t!("extract.failed", name = name, reason = why).into_owned()
                });
            }
        }
    }
    (all, missing)
}

impl Explorer {
    /// Copies the text of `items`.
    pub(crate) fn extract_text(&mut self, items: Vec<(PathBuf, bool)>, cx: &mut Context<Self>) {
        if !has_text(&items) {
            self.error = Some(t!("extract.not_these").into_owned());
            cx.notify();
            return;
        }
        // Reading pictures takes a moment.
        self.tell(t!("extract.reading").into_owned(), cx);
        let files: Vec<PathBuf> = items.into_iter().map(|(path, _)| path).collect();
        let shell = Arc::clone(&self.services.shell);
        let tx = self.events_tx.clone();
        spawn_thread("extract-text", move || {
            let (text, missing) = read_all(shell.as_ref(), &files);
            if !text.is_empty() {
                let words = text.split_whitespace().count();
                let copied = shell
                    .set_clipboard_text(&text)
                    .map(|()| {
                        t!(
                            "extract.copied",
                            count = arke_core::format::format_count(words)
                        )
                        .into_owned()
                    })
                    .map_err(|e| e.to_string());
                // Ignored: the tab that asked is closed.
                let _ = tx.send(AppEvent::Notice(copied));
            }
            if let Some(missing) = missing {
                let _ = tx.send(AppEvent::Notice(Err(missing)));
            }
        });
    }

    pub(in crate::explorer) fn extract_selected(
        &mut self,
        _: &super::ExtractText,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let targets = self.menu_targets();
        self.extract_text(targets, cx);
    }
}
