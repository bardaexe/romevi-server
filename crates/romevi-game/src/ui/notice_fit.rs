// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which of the game's own notices shows a text whole.
//!
//! The game lays each kind out from its own files (`docs/design/GAME-UI.md`, 5.3). The help box
//! (`tip`) and the feed's lines (`toast`) wrap a text over as many lines as it takes. The others
//! have a fixed room and end in "…" or run off the screen: a card has one line for its title and
//! two for its text, the headline and the banner one line. A text that has no room in the kind asked
//! for is shown in one that has it, with its title in bold over it.
//!
//! The player's text size changes the rooms. At the normal size they are a little less than what
//! the files give, as letters differ in width; at the larger ones a little less than what was seen
//! in the game (2026-12-26), where the help box and the feed's lines end too: a text longer than
//! that comes in parts, one after the other.

use super::notice::{KINDS, Kind};

/// The category of a toast without a title or a picture, whose text has about four lines
/// (`toast_feedcat_skinny`).
const SKINNY_TOAST: u32 = 0xFDEC_CF42;

/// How many letters have room at one text size.
#[derive(Debug, PartialEq, Eq)]
pub struct Rooms {
    card_title: usize,
    card_text: usize,
    headline: usize,
    banner: usize,
    /// A toast without a title.
    skinny: usize,
    /// The help box and a line of the feed; no limit at the normal size.
    tip: usize,
    toast: usize,
}

const NORMAL: Rooms = Rooms {
    card_title: 20,
    card_text: 44,
    headline: 24,
    banner: 40,
    skinny: 90,
    tip: usize::MAX,
    toast: usize::MAX,
};
/// The largest size. Seen there: a card's title of 20 and a headline of 24 whole, a card's text cut
/// after its first line's 10, a toast after 117 on five lines, a toast without a title after 47 on
/// two, a help box of 200 whole and the same under a title cut, a banner of 40 whole.
const EXTRA_LARGE: Rooms = Rooms {
    card_title: 20,
    card_text: 10,
    headline: 24,
    banner: 40,
    skinny: 40,
    tip: 150,
    toast: 90,
};
/// The two sizes between. A help box of 200 under a title was seen whole at the larger; the rest
/// was not seen, and is as at the largest size, where every text has less room.
const LARGER: Rooms = Rooms {
    tip: 220,
    ..EXTRA_LARGE
};

impl Rooms {
    /// The game's normal text size, which it calls small.
    pub const NORMAL_SIZE: u32 = 1;

    /// The rooms at the text size of the game's settings: small, medium, large and extra large,
    /// from 1 to 4. The game too takes less for the first and more for the last.
    pub fn at(size: u32) -> &'static Self {
        match size {
            0 | Self::NORMAL_SIZE => &NORMAL,
            2 | 3 => &LARGER,
            _ => &EXTRA_LARGE,
        }
    }
}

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
pub fn shown(kind: &'static Kind, title: &str, line: &str, rooms: &Rooms) -> Option<Shown> {
    let (title, line) = (marks(title.trim()), marks(line.trim()));
    if title.is_empty() && line.is_empty() {
        return None;
    }
    let one = if line.is_empty() { &title } else { &line };
    Some(match kind.name {
        "toast" => Shown::new(kind, "", one),
        "card"
            if !title.is_empty()
                && width(&title) <= rooms.card_title
                && width(&line) <= rooms.card_text =>
        {
            Shown::new(kind, &title, &line)
        }
        "banner" => {
            let words = if title.is_empty() { &line } else { &title };
            if width(words) <= rooms.banner {
                Shown::new(kind, words, "")
            } else {
                Shown::new(named("tip"), "", words)
            }
        }
        "big" if title.is_empty() && width(&line) <= rooms.headline => Shown::new(kind, &line, ""),
        "big" if !title.is_empty() && width(&title) <= rooms.headline => {
            Shown::new(kind, &title, &line)
        }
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

/// `whole` as the notices that hold every word of it: itself, or its parts when its kind has less
/// room than its text takes.
pub fn parts(whole: &Shown, rooms: &Rooms) -> Vec<Shown> {
    let most = match whole.kind.name {
        "tip" => rooms.tip,
        "toast" => rooms.toast,
        _ => return vec![whole.clone()],
    };
    pages(&whole.line, most)
        .iter()
        .map(|page| Shown::new(whole.kind, "", page))
        .collect()
}

/// The same words as toasts one after the other, for a player who turned the game's help off in
/// their settings: the game refuses a tip then.
pub fn without_tips(tip: &Shown, rooms: &Rooms) -> Vec<Shown> {
    pages(&tip.line, rooms.skinny)
        .into_iter()
        .map(|page| Shown {
            category: SKINNY_TOAST,
            ..Shown::new(named("card"), "", &page)
        })
        .collect()
}

/// The mark before and after words in bold.
const BOLD: &str = "~b~";

/// `title` in bold on a line of its own, over `line`.
fn under(title: &str, line: &str) -> String {
    match (title.is_empty(), line.is_empty()) {
        (true, _) => line.to_owned(),
        (_, true) => title.to_owned(),
        _ => format!("{BOLD}{title}{BOLD}~n~{line}"),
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
    const A_LINE: usize = NORMAL.card_text / 2;
    pieces(text)
        .into_iter()
        .map(|piece| if piece == "~n~" { A_LINE } else { room(piece) })
        .sum()
}

/// `text` in parts of at most `most` letters' room, cut between words where there is a space. Words
/// in bold that a cut goes through are bold in both parts.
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
    let mut bold = false;
    pages
        .into_iter()
        .map(|page| {
            let before = if bold { BOLD } else { "" };
            bold ^= page.matches(BOLD).count() % 2 == 1;
            let after = if bold { BOLD } else { "" };
            format!("{before}{}{after}", page.trim())
        })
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
        let shown = shown(named(kind), title, line, &NORMAL).unwrap();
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
        assert!(shown(named("card"), " ", "", &NORMAL).is_none());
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
        let tip = shown(named("tip"), "Help", &long(), &NORMAL).unwrap();
        let toasts = without_tips(&tip, &NORMAL);
        assert!(toasts.len() >= 3);
        for toast in &toasts {
            assert_eq!((toast.kind.name, toast.category), ("card", SKINNY_TOAST));
            assert!(toast.title.is_empty() && width(&toast.line) <= NORMAL.skinny);
        }
        let words: Vec<&str> = toasts
            .iter()
            .flat_map(|toast| toast.line.split_whitespace())
            .collect();
        assert_eq!(words.join(" "), tip.line);
        // One word longer than a toast is cut, not lost.
        assert_eq!(pages(&"x".repeat(200), NORMAL.skinny).concat().len(), 200);
    }

    #[test]
    fn at_the_normal_text_size_a_help_box_and_a_toast_are_never_in_parts() {
        for kind in ["tip", "toast"] {
            let whole = shown(named(kind), "Help", &long(), Rooms::at(1)).unwrap();
            let parts = parts(&whole, Rooms::at(1));
            assert_eq!(parts.len(), 1, "{kind}");
            assert_eq!(parts[0].line, whole.line, "{kind}");
        }
    }

    #[test]
    fn at_a_larger_text_size_every_word_is_in_a_part_that_has_room() {
        for (size, tips, toasts) in [(2, 2, 3), (3, 2, 3), (4, 2, 3)] {
            let rooms = Rooms::at(size);
            let title = "A title of forty letters over this text.";
            for (kind, count) in [("tip", tips), ("toast", toasts), ("card", tips)] {
                let whole = shown(named(kind), title, &long(), rooms).unwrap();
                let parts = parts(&whole, rooms);
                assert_eq!(parts.len(), count, "{kind} at {size}");
                assert!(parts.iter().all(|part| part.kind.name == whole.kind.name));
                assert!(parts.iter().all(|part| width(&part.line) <= rooms.tip));
                let all: Vec<&str> = parts.iter().map(|part| part.line.as_str()).collect();
                assert_eq!(all.join(" "), whole.line, "{kind} at {size}");
            }
        }
    }

    #[test]
    fn a_card_s_words_become_a_help_box_where_large_letters_leave_no_room() {
        let words = "Your car was sold for $500.";
        let kind = |size| {
            let shown = shown(named("card"), "Garage", words, Rooms::at(size));
            shown.unwrap().kind.name
        };
        assert_eq!([1, 2, 3, 4].map(kind), ["card", "tip", "tip", "tip"]);
        assert_eq!(Rooms::at(0), Rooms::at(1));
        assert_eq!(Rooms::at(9), Rooms::at(4));
    }

    #[test]
    fn bold_words_that_a_cut_goes_through_are_bold_in_both_parts() {
        assert_eq!(
            pages("Go ~b~to the garage~b~ now", 8),
            ["Go ~b~to~b~", "~b~the~b~", "~b~garage~b~", "now"]
        );
    }

    #[test]
    fn a_long_text_stays_long_enough_to_be_read() {
        let tip = |text: &str| shown(named("tip"), "", text, &NORMAL).unwrap();
        let time = |text: &str| tip(text).seconds();
        assert_eq!(time("Hi"), named("tip").seconds);
        assert!(time(&long()) > 14.0);
    }
}
