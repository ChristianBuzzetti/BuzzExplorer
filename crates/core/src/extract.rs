// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! All the text of a file, to copy it: text files as they are, web pages without their marks,
//! Word, `PowerPoint` and PDF files line by line, workbooks as rows of cells between tabs (which
//! a workbook takes when they are pasted). Pictures are for the system to read, see
//! [`Source::Picture`]. Background threads only.

use std::fs::File;
use std::io::{self, Cursor, Read as _};
use std::panic::AssertUnwindSafe;
use std::path::Path;

use crate::filetype::{FileKind, kind_for_extension};
use crate::office::{OfficeKind, office_kind};

/// Files larger than this aren't read: nobody pastes that much.
const MOST: u64 = 64 * 1024 * 1024;

/// Where the text of a file comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The file is text.
    Text,
    /// What a web page shows.
    Html,
    /// A Word, Excel or `PowerPoint` file.
    Office(OfficeKind),
    /// Its text, or that in the pictures of its pages where it is scanned.
    Pdf,
    /// Only what the system reads in it.
    Picture,
}

/// Why a file's text could not be read.
#[derive(Debug)]
pub enum Failure {
    /// More than is read.
    TooLarge,
    /// Not text after all, or damaged, or locked with a password.
    Unreadable,
    /// It could not be opened or read.
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// What the file `name` has its text in, told by the name alone; `None` for one that has none (a
/// program, a song).
pub fn source(name: &str) -> Option<Source> {
    if let Some(office) = office_kind(name) {
        return Some(Source::Office(office));
    }
    let ext = name
        .rsplit_once('.')
        .map_or_default(|(_, ext)| ext.to_ascii_lowercase());
    match ext.as_str() {
        "pdf" => return Some(Source::Pdf),
        "htm" | "html" | "xhtml" => return Some(Source::Html),
        "svg" => return Some(Source::Text),
        _ => {}
    }
    match kind_for_extension(&ext) {
        FileKind::Image => Some(Source::Picture),
        FileKind::Video
        | FileKind::Audio
        | FileKind::Archive
        | FileKind::Executable
        | FileKind::Font
        | FileKind::DiskImage
        | FileKind::Pdf
        | FileKind::Document
        | FileKind::Spreadsheet
        | FileKind::Presentation => None,
        _ => Some(Source::Text),
    }
}

/// The text of the file `path`; `ansi` reads a text in the system's code page. Empty for a picture
/// and for a PDF of pictures.
pub fn text_of(path: &Path, ansi: &dyn Fn(&[u8]) -> String) -> Result<String, Failure> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let source = source(&name).ok_or(Failure::Unreadable)?;
    if source == Source::Picture {
        return Ok(String::new());
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(MOST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST {
        return Err(Failure::TooLarge);
    }
    // The parsers are others' code, and files can be anything.
    let read = AssertUnwindSafe(|| read(source, bytes, ansi));
    std::panic::catch_unwind(read).unwrap_or(Err(Failure::Unreadable))
}

fn read(source: Source, bytes: Vec<u8>, ansi: &dyn Fn(&[u8]) -> String) -> Result<String, Failure> {
    let mut lines = String::new();
    let mut add = |line: &str| -> Option<()> {
        lines.push_str(line);
        lines.push('\n');
        None
    };
    match source {
        Source::Picture => {}
        Source::Text => {
            let decoded = crate::text::decode_text(&bytes, ansi);
            return decoded.map(|(text, _)| text).ok_or(Failure::Unreadable);
        }
        Source::Html => {
            let decoded = crate::text::decode_text(&bytes, ansi);
            let (text, _) = decoded.ok_or(Failure::Unreadable)?;
            return Ok(plain(&text));
        }
        Source::Office(OfficeKind::Workbook) => {
            return crate::office::workbook_text(&bytes).map_err(|_bad| Failure::Unreadable);
        }
        Source::Office(kind) => {
            let read =
                crate::office::search_text(Cursor::new(bytes), kind, true, &mut || false, &mut add);
            if read.is_err() {
                return Err(Failure::Unreadable);
            }
        }
        Source::Pdf => {
            let read = crate::pdf_text::search_text(bytes.as_slice(), &mut |_| false, &mut add);
            if read == crate::office::Searched::Broken && lines.is_empty() {
                return Err(Failure::Unreadable);
            }
        }
    }
    lines.truncate(lines.trim_end().len());
    Ok(lines)
}

/// Marks whose text nobody sees.
const UNSEEN: [&str; 6] = ["script", "style", "head", "template", "noscript", "svg"];
/// Marks that begin a line.
const LINES: [&str; 28] = [
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "tr",
    "table",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "nav",
    "aside",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "blockquote",
    "form",
    "hr",
    "dt",
    "dd",
    "title",
];

/// What a reader sees of the web page `html`.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            push_text(&mut out, rest);
            break;
        };
        push_text(&mut out, &rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let name: String = rest[1..]
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let closing = rest.starts_with("</");
        if name.is_empty() && !closing && !rest.starts_with("<!") && !rest.starts_with("<?") {
            // A lone sign, as in "a < b".
            push_text(&mut out, "<");
            rest = &rest[1..];
            continue;
        }
        let Some(end) = tag_end(rest) else {
            break;
        };
        let alone = rest[..end].ends_with('/');
        rest = &rest[end + 1..];
        if !closing && !alone && UNSEEN.contains(&name.as_str()) {
            rest = after_close(rest, &name);
        } else if LINES.contains(&name.as_str()) {
            out.truncate(out.trim_end_matches(' ').len());
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
        } else if matches!(name.as_str(), "td" | "th") && closing {
            out.push('\t');
        }
    }
    out.truncate(out.trim_end().len());
    let start = out.len() - out.trim_start().len();
    out.split_off(start)
}

/// Where the tag `rest` begins with ends: at the first `>` out of quotes.
fn tag_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    rest.bytes().position(|byte| {
        match (quote, byte) {
            (None, b'>') => return true,
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            _ => {}
        }
        false
    })
}

/// What follows the end of the element `name`.
fn after_close<'a>(rest: &'a str, name: &str) -> &'a str {
    let mut from = 0;
    while let Some(at) = rest[from..].find("</") {
        let at = from + at + 2;
        let named = rest
            .get(at..at + name.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(name));
        if named {
            return rest[at..].find('>').map_or("", |end| &rest[at + end + 1..]);
        }
        from = at;
    }
    ""
}

/// Adds `text`, its runs of white space as one space and its entities as what they stand for.
fn push_text(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_ascii_whitespace() {
            if !out.is_empty() && !out.ends_with([' ', '\n', '\t']) {
                out.push(' ');
            }
            rest = &rest[1..];
        } else if c == '&'
            && let Some((found, len)) = entity(rest)
        {
            out.push(found);
            rest = &rest[len..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
}

/// The entity `text` begins with, and its length.
fn entity(text: &str) -> Option<(char, usize)> {
    const NAMES: &[(&str, char)] = &[
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("nbsp", ' '),
        ("copy", '©'),
        ("reg", '®'),
        ("trade", '™'),
        ("euro", '€'),
        ("pound", '£'),
        ("hellip", '…'),
        ("mdash", '—'),
        ("ndash", '–'),
        ("lsquo", '‘'),
        ("rsquo", '’'),
        ("ldquo", '“'),
        ("rdquo", '”'),
        ("laquo", '«'),
        ("raquo", '»'),
        ("bull", '•'),
        ("middot", '·'),
        ("deg", '°'),
        ("ordf", 'ª'),
        ("ordm", 'º'),
        ("iexcl", '¡'),
        ("iquest", '¿'),
        ("times", '×'),
        ("rarr", '→'),
        ("larr", '←'),
    ];
    let end = text.char_indices().take(12).find(|(_, c)| *c == ';')?.0;
    let name = &text[1..end];
    let found = if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        char::from_u32(code)?
    } else if let Some((_, c)) = NAMES.iter().find(|(known, _)| *known == name) {
        *c
    } else {
        accented(name)?
    };
    Some((found, end + 1))
}

/// `eacute` and the like: a letter, and the mark on it.
fn accented(name: &str) -> Option<char> {
    const MARKS: &[(&str, &str, &str)] = &[
        ("acute", "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
        ("grave", "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ("circ", "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ("uml", "aeiouAEIOU", "äëïöüÄËÏÖÜ"),
        ("tilde", "anoANO", "ãñõÃÑÕ"),
        ("cedil", "cC", "çÇ"),
    ];
    let letter = name.chars().next().filter(char::is_ascii_alphabetic)?;
    let (_, plain, marked) = MARKS.iter().find(|(mark, ..)| *mark == &name[1..])?;
    marked.chars().nth(plain.find(letter)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ansi(_: &[u8]) -> String {
        "ansi".to_owned()
    }

    #[test]
    fn files_with_text_are_told_by_their_name() {
        assert_eq!(source("a.txt"), Some(Source::Text));
        assert_eq!(source("a.json"), Some(Source::Text));
        assert_eq!(source("Makefile"), Some(Source::Text));
        assert_eq!(source("a.HTML"), Some(Source::Html));
        assert_eq!(source("a.PDF"), Some(Source::Pdf));
        assert_eq!(source("a.docx"), Some(Source::Office(OfficeKind::Document)));
        assert_eq!(source("a.png"), Some(Source::Picture));
        for none in ["a.exe", "a.mp3", "a.zip", "a.doc", "a.mp4"] {
            assert_eq!(source(none), None, "{none}");
        }
    }

    #[test]
    fn a_web_page_is_what_is_seen_of_it() {
        let page = "<!DOCTYPE html><html><head><title>T</title><style>p{}</style></head>\n\
            <body><h1>Hola &amp; chau</h1><!-- no --><p>Uno\n   dos <b>tres</b>&nbsp;&#225;\
            &ntilde;&eacute;</p><script>if (a < b) x('</p>')</script><ul><li>a</li><li>b</li></ul>\
            <table><tr><td title=\"x > y\">1</td><td>2</td></tr></table>1 < 2</body></html>";
        assert_eq!(
            plain(page),
            "Hola & chau\n\nUno dos tres áñé\n\na\n\nb\n\n1\t2\t\n\n1 < 2"
        );
        assert_eq!(plain("a <b"), "a");
        assert_eq!(plain("&foo; & &#xZZ;"), "&foo; & &#xZZ;");
    }

    #[test]
    fn text_files_come_as_they_are_and_others_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let text = at("a.txt", "uno\r\n  dos\r\n".as_bytes());
        assert_eq!(text_of(&text, &ansi).unwrap(), "uno\r\n  dos\r\n");
        let old = at("old.txt", &[b'a', 0xF1, b'o', 0xE9]);
        assert_eq!(text_of(&old, &ansi).unwrap(), "ansi");
        let binary = at("b.dat", &[1, 0, 0, 0, 2, 9, 0, 0, 0]);
        assert!(matches!(text_of(&binary, &ansi), Err(Failure::Unreadable)));
        let broken = at("b.docx", b"not a zip");
        assert!(matches!(text_of(&broken, &ansi), Err(Failure::Unreadable)));
        assert!(matches!(
            text_of(&dir.path().join("gone.txt"), &ansi),
            Err(Failure::Io(_))
        ));
    }

    #[test]
    fn a_pdf_and_a_page_of_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        std::fs::write(
            &path,
            crate::pdf_text::fixtures::pdf(&[&["Uno", "Dos"], &["Tres"]], true),
        )
        .unwrap();
        assert_eq!(text_of(&path, &ansi).unwrap(), "Uno\nDos\nTres");
        std::fs::write(&path, crate::pdf_text::fixtures::pdf(&[&[]], true)).unwrap();
        assert_eq!(text_of(&path, &ansi).unwrap(), "");
    }
}
