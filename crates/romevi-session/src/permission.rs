// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a server wants of its players beyond playing, said before they join: a resource names it in
//! its manifest with a reason (`permissions`, and the sites of `ui_sites`), the server gathers it
//! ([`gathered`]) and tells the player's launcher page by page ([`page`]), which asks the player
//! once, before the join. The game asks nobody: it does what the launcher says is allowed, and
//! refuses the rest, whatever the server says ([`Refusal`]).

use serde::{Deserialize, Serialize};

/// The fields of a player's ROME VI profile a manifest may name: they go to the launcher as
/// [`PROFILE`] with the field. The fields every server gets are not asked for.
pub const FIELDS: [&str; 2] = ["email", "about"];
/// A manifest's name for pictures of the player's game (`player:TakePhoto`).
pub const SCREENSHOTS: &str = "screenshots";
/// A manifest's name for recordings of the player's voice (`player:RecordVoice`).
pub const MICROPHONE: &str = "microphone";
/// A manifest's name for recordings of the player's game (`player:RecordScreen`).
pub const SCREEN: &str = "screen";
/// A manifest's name for files the server adds while the player plays.
pub const LATE_FILES: &str = "late_files";
/// A manifest's name for the reason of its sites, which `ui_sites` lists.
pub const SITES: &str = "sites";
/// Every name a manifest's `permissions` takes, in the order the player is asked.
pub const NAMES: [&str; 7] = [
    SCREENSHOTS,
    MICROPHONE,
    SCREEN,
    "email",
    "about",
    LATE_FILES,
    SITES,
];
/// The kind of a profile field.
pub const PROFILE: &str = "profile";
/// The kind of a site on the web that pages or the server's radio reach.
pub const SITE: &str = "site";

/// The longest reason, in characters.
pub const MAX_REASON: usize = 120;
/// The most wishes a server tells; the most resources named with one, the rest only counted.
pub const MAX_WISHES: usize = 64;
pub const MAX_REASONS: usize = 4;
/// The most bytes of wishes in one page: sealed for the launcher, in hex, a page is twice as long, and
/// it goes in one frame.
const PAGE_BYTES: usize = 3900;

/// Why one resource wants something: its own words. A site may come without any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub resource: String,
    pub reason: String,
}

/// One thing a server wants of its players.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wish {
    /// [`PROFILE`], [`SITE`], or the manifest's own name for it.
    pub kind: String,
    /// The field, or the site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    /// The first resources that want it, and why.
    pub reasons: Vec<Reason>,
    /// How many more do.
    pub more: usize,
}

/// What one running resource wants.
#[derive(Clone, Copy, Debug)]
pub struct Asks<'a> {
    pub resource: &'a str,
    /// Its manifest's `permissions`: a name of [`NAMES`] and the reason.
    pub named: &'a [(String, String)],
    pub sites: &'a [String],
}

/// A reason as it is kept: one line of 1 to [`MAX_REASON`] characters. None when it is not one.
pub fn checked_reason(reason: &str) -> Option<&str> {
    let reason = reason.trim();
    let fits = (1..=MAX_REASON).contains(&reason.chars().count());
    (fits && !reason.chars().any(char::is_control)).then_some(reason)
}

/// `kind` (and `what`) as `resources` want it, each with its reason: none when nobody does.
fn wish<'a>(
    kind: &str,
    what: Option<&str>,
    resources: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<Wish> {
    let mut reasons: Vec<Reason> = resources
        .map(|(resource, reason)| Reason {
            resource: resource.to_owned(),
            reason: reason.to_owned(),
        })
        .collect();
    let more = reasons.len().saturating_sub(MAX_REASONS);
    reasons.truncate(MAX_REASONS);
    (!reasons.is_empty()).then(|| Wish {
        kind: kind.to_owned(),
        what: what.map(str::to_owned),
        reasons,
        more,
    })
}

/// What the running resources want together, each thing once with everyone's reason: in the order
/// of [`NAMES`], then the sites by name. Past [`MAX_WISHES`] a wish is left out, and so never
/// allowed: how many were.
pub fn gathered(asks: &[Asks<'_>]) -> (Vec<Wish>, usize) {
    let reason_of = |ask: &Asks<'_>, wanted: &str| {
        let found = ask.named.iter().find(|(name, _)| name == wanted);
        found.map(|(_, reason)| reason.clone())
    };
    let mut wishes = Vec::new();
    for name in NAMES.into_iter().filter(|name| *name != SITES) {
        let wanting: Vec<(&str, String)> = asks
            .iter()
            .filter_map(|ask| Some((ask.resource, reason_of(ask, name)?)))
            .collect();
        let (kind, what) = if FIELDS.contains(&name) {
            (PROFILE, Some(name))
        } else {
            (name, None)
        };
        let resources = wanting.iter().map(|(one, why)| (*one, why.as_str()));
        wishes.extend(wish(kind, what, resources));
    }
    let sites: std::collections::BTreeSet<&String> =
        asks.iter().flat_map(|ask| ask.sites).collect();
    for site in sites {
        let wanting: Vec<(&str, String)> = asks
            .iter()
            .filter(|ask| ask.sites.contains(site))
            .map(|ask| (ask.resource, reason_of(ask, SITES).unwrap_or_default()))
            .collect();
        let resources = wanting.iter().map(|(one, why)| (*one, why.as_str()));
        wishes.extend(wish(SITE, Some(site), resources));
    }
    let left_out = wishes.len().saturating_sub(MAX_WISHES);
    wishes.truncate(MAX_WISHES);
    (wishes, left_out)
}

/// The page of `wishes` that starts at `at`, and where the next one starts: at least one wish while
/// there is any, and no more than fit one answer to the launcher.
pub fn page(wishes: &[Wish], at: usize) -> (&[Wish], Option<usize>) {
    let rest = wishes.get(at..).unwrap_or_default();
    let mut bytes = 0;
    let fit = rest
        .iter()
        .take_while(|wish| {
            bytes += serde_json::to_string(wish).map_or(PAGE_BYTES, |json| json.len()) + 1;
            bytes <= PAGE_BYTES
        })
        .count()
        .max(1)
        .min(rest.len());
    let next = at + fit;
    (&rest[..fit], (next < wishes.len()).then_some(next))
}

/// Why a game refuses what the player did not allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// They answered no, or took a yes back.
    NotAllowed,
    /// Nobody asked them: the server came to want it after they joined.
    NotAsked,
    /// There is no launcher to ask them (a bot), or it does not answer.
    NoLauncher,
}

impl Refusal {
    /// The words a script hears; `what` is what was wanted ("screenshots").
    pub fn words(self, what: &str) -> String {
        match self {
            Refusal::NotAllowed => format!("the player did not allow {what}"),
            Refusal::NotAsked => format!(
                "the player was not asked about {what} before joining; they are asked at their next join"
            ),
            Refusal::NoLauncher => format!("the player has no launcher to be asked about {what}"),
        }
    }

    /// Whether `why`, from a game, is one of these about `what`: a script hears it as it is.
    pub fn is(why: &str, what: &str) -> bool {
        [Self::NotAllowed, Self::NotAsked, Self::NoLauncher]
            .iter()
            .any(|refusal| refusal.words(what) == why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[(&str, &str)]) -> Vec<(String, String)> {
        names
            .iter()
            .map(|(name, reason)| ((*name).to_owned(), (*reason).to_owned()))
            .collect()
    }

    #[test]
    fn what_several_resources_want_is_one_wish_with_each_ones_reason() {
        let shop = named(&[("late_files", "New cars"), ("email", "Your receipts")]);
        let news = named(&[("email", "Our newsletter"), ("sites", "The map's pictures")]);
        let cdn = ["https://cdn.example.com".to_owned()];
        let (wishes, left_out) = gathered(&[
            Asks {
                resource: "shop",
                named: &shop,
                sites: &cdn,
            },
            Asks {
                resource: "news",
                named: &news,
                sites: &cdn,
            },
        ]);
        let expected = serde_json::json!([
            { "kind": "profile", "what": "email", "more": 0, "reasons": [
                { "resource": "shop", "reason": "Your receipts" },
                { "resource": "news", "reason": "Our newsletter" }] },
            { "kind": "late_files", "more": 0, "reasons": [
                { "resource": "shop", "reason": "New cars" }] },
            { "kind": "site", "what": "https://cdn.example.com", "more": 0, "reasons": [
                { "resource": "shop", "reason": "" },
                { "resource": "news", "reason": "The map's pictures" }] },
        ]);
        assert_eq!(serde_json::to_value(&wishes).unwrap(), expected);
        assert_eq!(left_out, 0);
    }

    /// The longest list there can be: every reason in four-byte letters, every name at its longest.
    fn longest() -> (Vec<Wish>, usize) {
        let resources: Vec<String> = (0..MAX_REASONS * 2).map(|n| format!("{n:064}")).collect();
        let reason = "\u{1F600}".repeat(MAX_REASON);
        let wants: Vec<(String, String)> = NAMES
            .iter()
            .map(|name| ((*name).to_owned(), reason.clone()))
            .collect();
        let sites: Vec<String> = (0..MAX_WISHES * 2)
            .map(|n| format!("https://{n:0200}.example.com"))
            .collect();
        let asks: Vec<Asks<'_>> = resources
            .iter()
            .map(|resource| Asks {
                resource,
                named: &wants,
                sites: &sites,
            })
            .collect();
        gathered(&asks)
    }

    #[test]
    fn the_list_is_bounded_and_goes_in_pages_that_fit_a_frame_sealed() {
        let (wishes, left_out) = longest();
        assert_eq!(wishes.len(), MAX_WISHES);
        assert_eq!(left_out, NAMES.len() - 1 + MAX_WISHES * 2 - MAX_WISHES);
        assert!(
            wishes
                .iter()
                .all(|wish| (wish.reasons.len(), wish.more) == (MAX_REASONS, MAX_REASONS))
        );
        let (mut at, mut told) = (Some(0), Vec::new());
        while let Some(start) = at {
            let (some, next) = page(&wishes, start);
            assert!(!some.is_empty());
            let clear =
                serde_json::json!({ "mark": "0123456789abcdef", "wishes": some, "next": 64 });
            // Sealed: `LEASE`, a nonce, then the text and its tag, two hex digits a byte.
            let sealed = "LEASE  ".len() + 2 * (12 + clear.to_string().len() + 16);
            assert!(sealed < crate::FRAME_LIMIT, "{sealed}");
            told.extend_from_slice(some);
            at = next;
        }
        assert_eq!(told, wishes);
        assert_eq!(page(&wishes, 9999), (&[][..], None), "an unknown place");
        assert_eq!(page(&[], 0), (&[][..], None));
    }

    #[test]
    fn a_reason_is_one_short_line() {
        assert_eq!(checked_reason(" Your receipts "), Some("Your receipts"));
        assert_eq!(checked_reason("  "), None);
        assert_eq!(checked_reason("two\nlines"), None);
        assert_eq!(
            checked_reason(&"a".repeat(MAX_REASON)).map(str::len),
            Some(MAX_REASON)
        );
        assert_eq!(checked_reason(&"a".repeat(MAX_REASON + 1)), None);
    }

    #[test]
    fn a_games_refusal_is_known_by_its_words() {
        let words = Refusal::NotAsked.words(SCREENSHOTS);
        assert!(
            words.len() <= crate::photo::MAX_WHY,
            "it reaches the server whole"
        );
        assert!(Refusal::is(&words, SCREENSHOTS));
        assert!(!Refusal::is(&words, "sites") && !Refusal::is("HDR", SCREENSHOTS));
    }
}
