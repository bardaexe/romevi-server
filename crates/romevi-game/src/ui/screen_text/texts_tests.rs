// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the texts resources keep.

use super::layout::Text;
use super::texts::{MOST_CHARACTERS, MOST_NAME, MOST_TEXTS, Texts};

fn text(words: &str) -> Text {
    Text {
        text: words.into(),
        ..Text::default()
    }
}

fn shown(texts: &Texts) -> Vec<&str> {
    texts.each().map(|text| text.text.as_str()).collect()
}

#[test]
fn each_resource_keeps_its_own_texts_up_to_the_limit() {
    let mut texts = Texts::default();
    texts.set("hud", "speed", text("A")).unwrap();
    texts.set("race", "speed", text("B")).unwrap();
    for number in 1..MOST_TEXTS {
        texts.set("hud", &number.to_string(), text("A")).unwrap();
    }
    assert!(texts.set("hud", "one more", text("A")).is_err());
    texts.set("hud", "speed", text("changed")).unwrap();
    assert!(
        texts.each().any(|text| text.text == "changed"),
        "the same name replaces"
    );
    assert!(texts.remove("hud", "speed"));
    assert!(!texts.remove("hud", "speed"));
    assert!(!texts.remove("race", "nothing"));
    assert!(texts.remove_all("hud"));
    assert!(!texts.remove_all("hud"));
    assert_eq!(shown(&texts), vec!["B"], "another resource's stays");
    texts.clear();
    assert!(texts.is_empty());
}

#[test]
fn names_and_texts_have_their_lengths() {
    let mut texts = Texts::default();
    assert!(texts.set("hud", "", text("A")).is_err());
    assert!(
        texts
            .set("hud", &"n".repeat(MOST_NAME + 1), text("A"))
            .is_err()
    );
    assert!(texts.set("hud", "empty", text("")).is_err());
    assert!(
        texts
            .set("hud", "long", text(&"x".repeat(MOST_CHARACTERS + 1)))
            .is_err()
    );
    texts
        .set("hud", "umlauts", text(&"ä".repeat(MOST_CHARACTERS)))
        .unwrap();
    assert!(!texts.is_empty());
    // A resource whose last text went keeps nothing.
    assert!(texts.remove("hud", "umlauts"));
    assert!(texts.is_empty());
}
