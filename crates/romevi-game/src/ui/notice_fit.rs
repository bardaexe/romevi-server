// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which of the game's own notices shows a text whole.
//!
//! The game lays each kind out from its own files (`docs/design/GAME-UI.md`, 5.3). The help box
//! (`tip`) and the feed's lines (`toast`) wrap a text over as many lines as it takes. The others
//! have a fixed room and end in "…" or run off the screen: a card has one line for its title and
//! two for its text, the headline and the banner one line. A text that has no room in the kind asked
//! for is shown in one that has it, with its title in bold over it. The rooms here are a little
//! less than what the files give at the game's normal text size, as letters differ in width.

use super::notice::{KINDS, Kind};

/// The category of a toast without a title or a picture, whose text has about four lines
/// (`toast_feedcat_skinny`).
const SKINNY_TOAST: u32 = 0xFDEC_CF42;

/// How many letters have room: a card's title and text, the headline, the banner, and a toast
/// without a title.
const CARD_TITLE: usize = 20;
const CARD_TEXT: usize = 44;
const HEADLINE: usize = 24;
const BANNER: usize = 40;
const SKINNY: usize = 90;

/// How many letters a player reads in a second, and the time to notice there is something to read.
const LETTERS_A_SECOND: f32 = 15.0;
const NOTICED_AFTER: f32 = 2.0;

/// What the game is given to show: a record of `kind` with this category and these words.
#[derive(Clone, Debug)]
pub struct Shown {
    pub kind: &'static Kind,
    pub category: u32,
    pub title: String,
    pub line: String,
}

impl Shown {
    fn new(kind: &'static Kind, title: &str, line: &str) -> Self {
        Self {
            kind,
            category: kind.category,
            title: title.into(),
            line: line.into(),
        }
    }

    /// How long it stays when nobody said: its kind's own time, or longer for a long text.
    pub fn seconds(&self) -> f32 {
        let letters = width(&self.title) + width(&self.line);
        let read = NOTICED_AFTER + letters as f32 / LETTERS_A_SECOND;
        self.kind.seconds.max(read)
    }
}

/// The kind of this name, which is one of [`KINDS`].
fn named(name: &str) -> &'static Kind {
    KINDS
        .iter()
        .find(|kind| kind.name == name)
        .unwrap_or(&KINDS[0])
}

/// How `title` and `line` are shown when `kind` was asked for; none when there is nothing to show.
pub fn shown(kind: &'static Kind, title: &str, line: &str) -> Option<Shown> {
    let (title, line) = (marks(title.trim()), marks(line.trim()));
    if title.is_empty() && line.is_empty() {
        return None;
    }
    let one = if line.is_empty() { &title } else { &line };
    Some(match kind.name {
        "toast" => Shown::new(kind, "", one),
        "card" if !title.is_empty() && width(&title) <= CARD_TITLE && width(&line) <= CARD_TEXT => {
            Shown::new(kind, &title, &line)
        }
        "banner" => {
            let words = if title.is_empty() { &line } else { &title };
            if width(words) <= BANNER {
                Shown::new(kind, words, "")
            } else {
                Shown::new(named("tip"), "", words)
            }
        }
        "big" if title.is_empty() && width(&line) <= HEADLINE => Shown::new(kind, &line, ""),
        "big" if !title.is_empty() && width(&title) <= HEADLINE => Shown::new(kind, &title, &line),
        _ => Shown::new(named("tip"), "", &under(&title, &line)),
    })
}

/// `text` as the game's text fields take it: they read HTML, so its signs are written as HTML has
/// them, and a `<b>` in a text is shown, not followed.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            _ => out.push(letter),
        }
    }
    out
}

/// The same words as toasts one after the other, for a player who turned the game's help off in
/// their settings: the game refuses a tip then.
pub fn without_tips(tip: &Shown) -> Vec<Shown> {
    pages(&tip.line, SKINNY)
        .into_iter()
        .map(|page| Shown {
            category: SKINNY_TOAST,
            ..Shown::new(named("card"), "", &page)
        })
        .collect()
}

/// `title` in bold on a line of its own, over `line`.
fn under(title: &str, line: &str) -> String {
    match (title.is_empty(), line.is_empty()) {
        (true, _) => line.to_owned(),
        (_, true) => title.to_owned(),
        _ => format!("~b~{title}~b~~n~{line}"),
    }
}

/// A text's pieces: a mark of the game's (`~n~`: a new line, `~b~`: bold from here or no more, a
/// button, a picture or a colour by its name) or one letter.
fn pieces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let end = mark(rest).unwrap_or(first.len_utf8());
        let (piece, after) = rest.split_at(end);
        out.push(piece);
        rest = after;
    }
    out
}

/// The bytes of the mark `text` starts with, if it does.
fn mark(text: &str) -> Option<usize> {
    let inside = text.strip_prefix('~')?.split_once('~')?.0;
    let letter = inside.len() == 1 && inside.bytes().all(|b| b.is_ascii_lowercase());
    let named = ["INPUT", "BLIP_", "COLOR_"]
        .iter()
        .any(|start| inside.starts_with(start))
        && inside
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_|=,".contains(&b));
    (letter || named).then_some(inside.len() + 2)
}

/// `text` with every `~` that is not of a mark as a dash: the game would take what is between two
/// for a mark, and leave it out.
fn marks(text: &str) -> String {
    pieces(text)
        .into_iter()
        .map(|piece| if piece == "~" { "-" } else { piece })
        .collect()
}

/// How many letters' room a piece takes: none for a mark that only changes the text, two for a
/// button or a picture, and for a letter of the scripts whose letters are as wide as high.
fn room(piece: &str) -> usize {
    /// Where those scripts start (Hangul's letters; then Chinese, Japanese and the pictures).
    const WIDE: std::ops::Range<char> = '\u{1100}'..'\u{1200}';
    const WIDE_FROM: char = '\u{2E80}';
    if piece.len() > 1 && piece.starts_with('~') {
        return if piece.starts_with("~INPUT") || piece.starts_with("~BLIP") {
            2
        } else {
            0
        };
    }
    let wide = |c: char| WIDE.contains(&c) || c >= WIDE_FROM;
    if piece.chars().any(wide) { 2 } else { 1 }
}

/// How many letters' room `text` takes. A line break takes a card's line: what is left of the line
/// it ends is not known.
fn width(text: &str) -> usize {
    const A_LINE: usize = CARD_TEXT / 2;
    pieces(text)
        .into_iter()
        .map(|piece| if piece == "~n~" { A_LINE } else { room(piece) })
        .sum()
}

/// `text` in parts of at most `most` letters' room, cut between words where there is a space.
fn pages(text: &str, most: usize) -> Vec<String> {
    let mut pages = Vec::new();
    let mut page: Vec<&str> = Vec::new();
    let taken = |page: &[&str]| -> usize { page.iter().map(|piece| width(piece)).sum() };
    for piece in pieces(text) {
        if taken(&page) + width(piece) > most && !page.is_empty() {
            let cut = page.iter().rposition(|piece| *piece == " ");
            let next = page.split_off(cut.map_or(page.len(), |space| space + 1));
            pages.push(std::mem::replace(&mut page, next).concat());
        }
        page.push(piece);
    }
    pages.push(page.concat());
    pages
        .into_iter()
        .map(|page| page.trim().to_owned())
        .filter(|page| !page.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 200 letters in words of nine.
    fn long() -> String {
        "Press F1 ".repeat(23)[..200].to_owned()
    }

    fn as_shown(kind: &str, title: &str, line: &str) -> (&'static str, String, String) {
        let shown = shown(named(kind), title, line).unwrap();
        (shown.kind.name, shown.title, shown.line)
    }

    #[test]
    fn a_short_text_is_shown_as_the_kind_that_was_asked_for() {
        let none = String::new;
        assert_eq!(as_shown("tip", "", "Hi"), ("tip", none(), "Hi".into()));
        assert_eq!(as_shown("toast", "", "Hi"), ("toast", none(), "Hi".into()));
        assert_eq!(as_shown("toast", "Hi", ""), ("toast", none(), "Hi".into()));
        assert_eq!(
            as_shown("card", "Garage", "Sold"),
            ("card", "Garage".into(), "Sold".into())
        );
        assert_eq!(as_shown("big", "", "GO"), ("big", "GO".into(), none()));
        assert_eq!(
            as_shown("banner", "Wasted", "You died"),
            ("banner", "Wasted".into(), none())
        );
        assert!(shown(named("card"), " ", "").is_none());
    }

    #[test]
    fn a_text_without_room_is_shown_whole_in_the_help_box() {
        let text = long();
        let whole = text.trim();
        for kind in ["card", "big", "banner", "tip"] {
            let (name, _, line) = as_shown(kind, "", &text);
            assert_eq!((name, line.as_str()), ("tip", whole), "{kind}");
        }
        assert_eq!(
            as_shown("toast", "", &text),
            ("toast", "".into(), whole.into())
        );
        let (name, title, line) = as_shown("card", "Help", &text);
        assert_eq!((name, title.as_str()), ("tip", ""));
        assert_eq!(line, format!("~b~Help~b~~n~{whole}"));
        // The headline has a line under it that wraps.
        assert_eq!(
            as_shown("big", "Help", &text),
            ("big", "Help".into(), whole.into())
        );
        // A card has two lines, not three.
        assert_eq!(as_shown("card", "Help", "One~n~Two").0, "card");
        assert_eq!(as_shown("card", "Help", "One~n~Two~n~Three").0, "tip");
    }

    #[test]
    fn a_tilde_of_the_text_is_never_taken_for_a_mark() {
        assert_eq!(marks("3~5 min, 10~20"), "3-5 min, 10-20");
        assert_eq!(marks("5~10~20 ~"), "5-10-20 -");
        let marked = "~b~Press~b~ ~INPUT_AIM|PromptId=CTX~~n~now ~COLOR_GREY~";
        assert_eq!(marks(marked), marked);
        assert_eq!(width("~b~Press~b~ ~INPUT_AIM~"), 8);
        assert_eq!(width("日本"), 4);
        assert_eq!(width("שלום"), 4);
    }

    #[test]
    fn html_s_marks_are_letters_like_any_other() {
        let html = "<b> & {x} &lt; ~b~END~b~";
        let shown = "&lt;b&gt; &amp; {x} &amp;lt; ~b~END~b~";
        assert_eq!(escaped(html), shown);
        assert_eq!(
            escaped("Bob <font size='90' & <"),
            "Bob &lt;font size='90' &amp; &lt;"
        );
    }

    #[test]
    fn with_help_off_a_long_tip_is_toasts_that_hold_every_word() {
        let tip = shown(named("tip"), "Help", &long()).unwrap();
        let toasts = without_tips(&tip);
        assert!(toasts.len() >= 3);
        for toast in &toasts {
            assert_eq!((toast.kind.name, toast.category), ("card", SKINNY_TOAST));
            assert!(toast.title.is_empty() && width(&toast.line) <= SKINNY);
        }
        let words: Vec<&str> = toasts
            .iter()
            .flat_map(|toast| toast.line.split_whitespace())
            .collect();
        assert_eq!(words.join(" "), tip.line);
        // One word longer than a toast is cut, not lost.
        assert_eq!(pages(&"x".repeat(200), SKINNY).concat().len(), 200);
    }

    #[test]
    fn a_long_text_stays_long_enough_to_be_read() {
        let time = |text: &str| shown(named("tip"), "", text).unwrap().seconds();
        assert_eq!(time("Hi"), named("tip").seconds);
        assert!(time(&long()) > 14.0);
    }
}
