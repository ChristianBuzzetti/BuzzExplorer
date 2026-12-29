// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What can be said to the window: the phrases a recognizer listens for, and what each asks. None
//! of them changes a file.

use std::collections::HashMap;
use std::hash::Hash;

/// Phrases listened for at once. The recognizer takes about a second to get ready for these, and
/// seconds for more, each time the folder changes.
const MOST: usize = 400;
/// Names longer than this are not said.
const LONGEST: usize = 60;

/// `text` as a recognizer writes it: letters and digits, one space between words, lowercase.
pub fn spoken(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        if !said.is_empty() {
            said.push(' ');
        }
        said.extend(word.chars().flat_map(char::to_lowercase));
    }
    said
}

/// The phrases listened for, and what each one asks.
#[derive(Clone, Debug)]
pub struct Phrases<T> {
    asks: HashMap<String, T>,
    said: Vec<String>,
}

impl<T> Default for Phrases<T> {
    fn default() -> Self {
        Self {
            asks: HashMap::new(),
            said: Vec::new(),
        }
    }
}

impl<T: Clone + Eq + Hash> Phrases<T> {
    /// Adds the ways to say `ask`, separated by `|`. One that says something already keeps it.
    pub fn add(&mut self, ways: &str, ask: &T) {
        for way in ways.split('|') {
            let way = spoken(way);
            if !way.is_empty() && self.said.len() < MOST && !self.asks.contains_key(&way) {
                self.asks.insert(way.clone(), ask.clone());
                self.said.push(way);
            }
        }
    }

    /// [`Self::add`] for the item `name`, which goes where the `*` of each way is.
    pub fn add_named(&mut self, ways: &str, name: &str, ask: &T) {
        let name = spoken(name);
        if name.is_empty() || name.chars().count() > LONGEST {
            return;
        }
        for way in ways.split('|') {
            self.add(&way.replace('*', &name), ask);
        }
    }

    /// Every phrase, in the order added.
    pub fn all(&self) -> &[String] {
        &self.said
    }

    /// What `heard` asks.
    pub fn ask(&self, heard: &str) -> Option<&T> {
        self.asks.get(&spoken(heard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_said_without_their_marks() {
        assert_eq!(spoken("Factura_julio-2026 (1)"), "factura julio 2026 1");
        assert_eq!(spoken(" ¡Descargas! "), "descargas");
        assert_eq!(spoken("..."), "");
    }

    #[test]
    fn a_phrase_asks_what_it_was_added_for() {
        let mut phrases = Phrases::default();
        phrases.add("volver|atrás", &1);
        phrases.add_named("abrir *|ir a *", "Mis_Fotos", &2);
        // Said already: the first keeps it.
        phrases.add("Volver", &3);
        assert_eq!(
            phrases.all(),
            ["volver", "atrás", "abrir mis fotos", "ir a mis fotos"]
        );
        assert_eq!(phrases.ask("Atrás."), Some(&1));
        assert_eq!(phrases.ask("volver"), Some(&1));
        assert_eq!(phrases.ask("Ir a mis fotos"), Some(&2));
        assert_eq!(phrases.ask("borrar mis fotos"), None);
    }

    #[test]
    fn there_are_never_too_many() {
        let mut phrases = Phrases::default();
        for n in 0..2000 {
            phrases.add_named("open *", &format!("file {n}"), &n);
        }
        phrases.add_named("open *", &"x".repeat(61), &0);
        assert_eq!(phrases.all().len(), MOST);
    }
}
