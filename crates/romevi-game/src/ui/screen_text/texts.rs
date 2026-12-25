// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/screen_text.rs` (`Texts`, `MOST_TEXTS`, `LONGEST`, the text's length
// from `parse`). Changed by the ROME VI contributors, 2026: the text's length checked where it is
// kept, a resource's texts cleared in one call that says whether there were any, made empty in a
// `const` for a static, names written out, a file of its own.

//! Every resource's texts on the screen, by name: kept until the resource takes one away, stops,
//! or the player leaves the server. A resource keeps at most [`MOST_TEXTS`].

use std::collections::BTreeMap;

use super::layout::Text;

/// The most texts one resource keeps.
pub const MOST_TEXTS: usize = 64;
/// The most characters of one text.
pub const MOST_CHARACTERS: usize = 512;
/// The longest name of a text, in bytes.
pub const MOST_NAME: usize = 64;

/// Every resource's texts, by name.
#[derive(Debug, Default)]
pub struct Texts {
    by_owner: BTreeMap<String, BTreeMap<String, Text>>,
}

impl Texts {
    /// No texts.
    pub const fn new() -> Self {
        Self {
            by_owner: BTreeMap::new(),
        }
    }

    /// Keep `text` as `owner`'s text `name`, in place of one of that name; why not.
    pub fn set(&mut self, owner: &str, name: &str, text: Text) -> Result<(), String> {
        if name.is_empty() || name.len() > MOST_NAME {
            return Err(format!("a text's name is 1 to {MOST_NAME} bytes"));
        }
        let characters = text.text.chars().count();
        if characters == 0 || characters > MOST_CHARACTERS {
            return Err(format!("a text is 1 to {MOST_CHARACTERS} characters"));
        }
        let own = self.by_owner.entry(owner.to_owned()).or_default();
        if own.len() >= MOST_TEXTS && !own.contains_key(name) {
            return Err(format!("a resource keeps at most {MOST_TEXTS} texts"));
        }
        own.insert(name.to_owned(), text);
        Ok(())
    }

    /// Take `owner`'s text `name` away; whether it was there.
    pub fn remove(&mut self, owner: &str, name: &str) -> bool {
        let Some(own) = self.by_owner.get_mut(owner) else {
            return false;
        };
        let removed = own.remove(name).is_some();
        if own.is_empty() {
            self.by_owner.remove(owner);
        }
        removed
    }

    /// Take every text of `owner` away; whether there was one.
    pub fn remove_all(&mut self, owner: &str) -> bool {
        self.by_owner
            .remove(owner)
            .is_some_and(|own| !own.is_empty())
    }

    /// Every resource's texts gone.
    pub fn clear(&mut self) {
        self.by_owner.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.by_owner.values().all(BTreeMap::is_empty)
    }

    /// Every text, the resources in name order and each one's by name.
    pub fn each(&self) -> impl Iterator<Item = &Text> {
        self.by_owner.values().flat_map(BTreeMap::values)
    }
}
