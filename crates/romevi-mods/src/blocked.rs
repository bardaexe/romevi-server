// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's list of blocked mods, once its signature was checked: what it says of a package,
//! which of two lists counts, and whether one is recent enough for programs.

use serde::{Deserialize, Serialize};

/// The form of the list this reads.
const FORMAT: u32 = 1;
/// A program is loaded only under a list signed within this many seconds.
pub const RECENT: u64 = 24 * 60 * 60;
/// How far a list's time may lie ahead of this PC's clock, in seconds.
const AHEAD: u64 = 60 * 60;
/// The longest reason shown, in characters.
const MAX_WHY: usize = 200;
/// The source that is off unless the list turns it on.
pub const VICE_MODS: &str = "vicemods";

/// The list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    pub format: u32,
    pub serial: u64,
    pub issued: u64,
    #[serde(default)]
    pub mods: Vec<BlockedFile>,
    #[serde(default)]
    pub creators: Vec<BlockedCreator>,
    #[serde(default)]
    pub pages: Vec<BlockedPage>,
    #[serde(default)]
    pub sources_off: Vec<SourceOff>,
    #[serde(default)]
    pub sources_on: Vec<String>,
}

/// One package, or one file in any package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedFile {
    pub sha256: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub why: String,
}

/// Everything one creator has at one source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedCreator {
    pub source: String,
    pub creator: String,
    #[serde(default)]
    pub why: String,
}

/// One mod in every version, by its address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedPage {
    pub page: String,
    #[serde(default)]
    pub why: String,
}

/// A source nothing new comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceOff {
    pub source: String,
    #[serde(default)]
    pub why: String,
}

/// What is known of a mod when it is looked for in the list.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asked<'a> {
    /// The package's SHA-256 and those of the files in it.
    pub hashes: &'a [String],
    pub source: &'a str,
    pub creator: &'a str,
    /// Its page and the address it is fetched from.
    pub addresses: &'a [&'a str],
}

fn same(one: &str, two: &str) -> bool {
    one.to_lowercase() == two.to_lowercase()
}

/// Whether `address` is `page` or below it.
fn below(address: &str, page: &str) -> bool {
    let (address, page) = (address.to_lowercase(), page.to_lowercase());
    let page = page.trim_end_matches('/');
    !page.is_empty()
        && address
            .strip_prefix(page)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn reason(why: &str) -> String {
    let why = crate::listing::clean(why, MAX_WHY);
    if why.is_empty() {
        "ROME VI blocked it".to_owned()
    } else {
        why
    }
}

impl Blocked {
    /// The list a signed text holds; none for another form or one from the future.
    pub fn read(payload: &[u8], now: u64) -> Option<Self> {
        let list: Self = serde_json::from_slice(payload).ok()?;
        (list.format == FORMAT && list.issued <= now.saturating_add(AHEAD)).then_some(list)
    }

    /// Whether this list takes the place of `kept`: never an older one.
    pub fn replaces(&self, kept: Option<&Self>) -> bool {
        kept.is_none_or(|kept| (self.serial, self.issued) >= (kept.serial, kept.issued))
    }

    /// Whether programs may be loaded under it at `now`.
    pub fn recent(&self, now: u64) -> bool {
        self.issued <= now.saturating_add(AHEAD) && now.saturating_sub(self.issued) <= RECENT
    }

    /// Why the mod is blocked, if it is.
    pub fn why(&self, asked: &Asked<'_>) -> Option<String> {
        let file = self
            .mods
            .iter()
            .find(|one| asked.hashes.iter().any(|hash| same(hash, &one.sha256)))
            .map(|one| &one.why);
        let creator = || {
            self.creators
                .iter()
                .find(|one| same(&one.source, asked.source) && same(&one.creator, asked.creator))
                .map(|one| &one.why)
        };
        let page = || {
            self.pages
                .iter()
                .find(|one| asked.addresses.iter().any(|at| below(at, &one.page)))
                .map(|one| &one.why)
        };
        file.or_else(creator).or_else(page).map(|why| reason(why))
    }

    /// Why nothing new comes from `source`, if it is off.
    pub fn off(&self, source: &str) -> Option<String> {
        if let Some(off) = self
            .sources_off
            .iter()
            .find(|off| same(&off.source, source))
        {
            return Some(reason(&off.why));
        }
        let on = self.sources_on.iter().any(|on| same(on, source));
        (same(source, VICE_MODS) && !on).then(vice_mods_off)
    }
}

/// Why Vice Mods is off when no list says otherwise.
pub fn vice_mods_off() -> String {
    "Vice Mods does not let ROME VI download for players yet".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn list() -> Blocked {
        let json = format!(
            r#"{{"format":1,"serial":4,"issued":{NOW},"later":"ignored",
            "mods":[{{"sha256":"{}","why":"Harmful"}}],
            "creators":[{{"source":"github","creator":"Bad"}}],
            "pages":[{{"page":"https://github.com/some/benches/","why":"Copied"}}],
            "sources_off":[{{"source":"gitlab","why":"Down"}}]}}"#,
            "ab".repeat(32)
        );
        Blocked::read(json.as_bytes(), NOW).unwrap()
    }

    #[test]
    fn a_mod_is_found_by_its_file_its_creator_or_its_page() {
        let list = list();
        let asked = Asked::default();
        assert_eq!(list.why(&asked), None);
        let hashes = ["AB".repeat(32)];
        let by_file = Asked {
            hashes: &hashes,
            ..asked
        };
        assert_eq!(list.why(&by_file).as_deref(), Some("Harmful"));
        let by_creator = Asked {
            source: "GitHub",
            creator: "bad",
            ..asked
        };
        assert_eq!(list.why(&by_creator).as_deref(), Some("ROME VI blocked it"));
        for (address, blocked) in [
            ("https://github.com/Some/Benches", true),
            ("https://github.com/some/benches/releases/a.zip", true),
            ("https://github.com/some/benches2", false),
        ] {
            let asked = Asked {
                addresses: &[address],
                ..asked
            };
            assert_eq!(list.why(&asked).is_some(), blocked, "{address}");
        }
    }

    #[test]
    fn sources_are_on_but_vice_mods_until_the_list_says_so() {
        let mut list = list();
        assert_eq!(list.off("gitlab").as_deref(), Some("Down"));
        assert_eq!(list.off("github"), None);
        assert_eq!(list.off("vicemods"), Some(vice_mods_off()));
        list.sources_on.push("vicemods".into());
        assert_eq!(list.off("vicemods"), None);
    }

    #[test]
    fn an_older_list_never_comes_back_and_programs_need_a_recent_one() {
        let kept = list();
        let older = Blocked {
            serial: 3,
            issued: NOW + 5,
            ..kept.clone()
        };
        assert!(!older.replaces(Some(&kept)) && kept.replaces(Some(&older)));
        assert!(kept.replaces(None) && kept.replaces(Some(&kept)));
        assert!(kept.recent(NOW + RECENT) && !kept.recent(NOW + RECENT + 1));
        assert!(!kept.recent(NOW - AHEAD - 1));
        let text = serde_json::to_vec(&kept).unwrap();
        assert!(Blocked::read(&text, NOW - AHEAD - 1).is_none());
        let other = Blocked { format: 2, ..kept };
        assert!(Blocked::read(&serde_json::to_vec(&other).unwrap(), NOW).is_none());
    }
}
