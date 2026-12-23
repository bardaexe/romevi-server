// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the owner decides about the anti-cheat: whether what it says raises flags, what the
//! server does at one, and how far resources are trusted. There is no setting that turns the
//! anti-cheat, its recording or its reports off.
use std::collections::{BTreeMap, BTreeSet};

use romevi_guard_api::Signal;
use romevi_guard_api::signal::{Category, Level, Source};

use super::flags::{State, Taken, category_word};
use crate::config::{Place, Setting, Takes, Value, choice, place};

const MODE: &str = "anticheat_mode";
const ON_SUSPECT: &str = "anticheat_on_suspect";
const ON_CONFIRMED: &str = "anticheat_on_confirmed";
const BAN_DAYS: &str = "anticheat_ban_days";
const TRUST_STRONG: &str = "anticheat_trust_strong";
const TRUST_PROOF: &str = "anticheat_trust_proof";

const RECORD: &str = "record";
const LIVE: &str = "live";
const MODES: Takes = Takes::Choice(&[RECORD, LIVE]);
/// The longest ban that ends, in days: ten years, as `/ban` has it.
const LONGEST_BAN_DAYS: u64 = 3650;
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// The most resources one trust setting names.
const MOST_TRUSTED: usize = 64;
const TRUSTED: Takes = Takes::List { most: MOST_TRUSTED };

/// The setting of one category.
const fn category(name: &'static str, place: Place) -> Setting {
    Setting::live(name, place, MODES, Value::Word(LIVE), module_path!())
}

pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        MODE,
        place("anticheat", "mode"),
        MODES,
        Value::Word(RECORD),
        module_path!(),
    ),
    category(
        "anticheat_category_movement",
        place("anticheat.categories", "movement"),
    ),
    category(
        "anticheat_category_combat",
        place("anticheat.categories", "combat"),
    ),
    category(
        "anticheat_category_entity",
        place("anticheat.categories", "entity"),
    ),
    category(
        "anticheat_category_economy",
        place("anticheat.categories", "economy"),
    ),
    category(
        "anticheat_category_protocol",
        place("anticheat.categories", "protocol"),
    ),
    category(
        "anticheat_category_integrity",
        place("anticheat.categories", "integrity"),
    ),
    category(
        "anticheat_category_environment",
        place("anticheat.categories", "environment"),
    ),
    category(
        "anticheat_category_resource",
        place("anticheat.categories", "resource"),
    ),
    Setting::live(
        ON_SUSPECT,
        place("anticheat", "on_suspect"),
        Takes::Choice(&["none", "kick"]),
        Value::Word("none"),
        module_path!(),
    ),
    Setting::live(
        ON_CONFIRMED,
        place("anticheat", "on_confirmed"),
        Takes::Choice(&["ban", "kick", "none"]),
        Value::Word("ban"),
        module_path!(),
    ),
    Setting::live(
        BAN_DAYS,
        place("anticheat", "ban_days"),
        Takes::Whole(0, LONGEST_BAN_DAYS, " days"),
        Value::Whole(0),
        module_path!(),
    ),
    Setting::live(
        TRUST_STRONG,
        place("anticheat", "trust_strong"),
        TRUSTED,
        Value::Unset,
        module_path!(),
    ),
    Setting::live(
        TRUST_PROOF,
        place("anticheat", "trust_proof"),
        TRUSTED,
        Value::Unset,
        module_path!(),
    ),
];

/// What the server does to a player at a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Kick,
    /// For this many seconds; none for ever.
    Ban(Option<u64>),
}

/// The owner's decisions, as the variables have them now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rules {
    pub(crate) live: bool,
    recorded: BTreeSet<Category>,
    on_suspect: Option<Action>,
    on_confirmed: Option<Action>,
    trust: BTreeMap<String, Level>,
}

impl Rules {
    pub(crate) fn read(variables: &BTreeMap<String, String>) -> Self {
        let is = |name: &str, word: &'static str| {
            let value = variables.get(name).map_or("", String::as_str);
            choice(&[word], value).is_some()
        };
        let days = variables
            .get(BAN_DAYS)
            .and_then(|days| days.trim().parse::<u64>().ok())
            .filter(|days| (1..=LONGEST_BAN_DAYS).contains(days));
        let on_confirmed = match () {
            () if is(ON_CONFIRMED, "none") => None,
            () if is(ON_CONFIRMED, "kick") => Some(Action::Kick),
            () => Some(Action::Ban(days.map(|days| days * SECONDS_PER_DAY))),
        };
        let mut trust = BTreeMap::new();
        for (name, level) in [(TRUST_STRONG, Level::Strong), (TRUST_PROOF, Level::Proof)] {
            let names = variables.get(name).map_or("", String::as_str);
            let names = names.split(|c: char| c.is_whitespace() || c == ',');
            trust.extend(
                names
                    .filter(|name| !name.is_empty())
                    .map(|name| (name.to_owned(), level)),
            );
        }
        Self {
            live: is(MODE, LIVE),
            recorded: Category::ALL
                .iter()
                .copied()
                .filter(|category| {
                    is(
                        &format!("anticheat_category_{}", category_word(*category)),
                        RECORD,
                    )
                })
                .collect(),
            on_suspect: is(ON_SUSPECT, "kick").then_some(Action::Kick),
            on_confirmed,
            trust,
        }
    }

    /// Whether a signal in `category` raises a flag, rather than being recorded alone.
    pub(crate) fn raises(&self, category: Category) -> bool {
        self.live && !self.recorded.contains(&category)
    }

    /// How sure `signal` may be at most: a resource's (`resource`) no surer than it is trusted.
    pub(crate) fn cap(&self, signal: &Signal, resource: Option<&str>) -> Level {
        match signal.source {
            Source::Resource => resource
                .and_then(|name| self.trust.get(name))
                .copied()
                .unwrap_or(Level::Suspicion),
            Source::Portal => Level::Suspicion,
            Source::ServerRule
            | Source::ServerDetector
            | Source::Client
            | Source::Launcher
            | Source::Admin => Level::Proof,
        }
    }

    /// What the server does itself after `taken`. A player who is confirmed and still here (an
    /// owner let them back in) is dealt with again when it happens again.
    pub(crate) fn action(&self, taken: &Taken) -> Option<Action> {
        match taken.flag.state {
            State::Clean | State::Watch => None,
            State::Suspect => self.on_suspect.filter(|_| taken.rose),
            State::Confirmed => self.on_confirmed.filter(|_| taken.again),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::flags::Flag;
    use super::*;

    fn rules(set: &[(&str, &str)]) -> Rules {
        let set = set.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned()));
        Rules::read(&set.collect())
    }

    fn taken(state: State, rose: bool, again: bool) -> Taken {
        let flag = Flag {
            state,
            count: 1,
            first_at: 0,
            last_at: 0,
            fades_in: None,
        };
        Taken { flag, rose, again }
    }

    #[test]
    fn by_default_nothing_raises_a_flag_and_a_confirmed_player_would_be_banned_for_ever() {
        let rules = rules(&[]);
        assert!(!Category::ALL.iter().any(|category| rules.raises(*category)));
        assert_eq!(rules.action(&taken(State::Watch, true, true)), None);
        assert_eq!(rules.action(&taken(State::Suspect, true, true)), None);
        let confirmed = taken(State::Confirmed, true, true);
        assert_eq!(rules.action(&confirmed), Some(Action::Ban(None)));
    }

    #[test]
    fn the_owner_chooses_what_raises_flags_and_what_happens_at_one() {
        let rules = rules(&[
            (MODE, "live"),
            ("anticheat_category_combat", "Record"),
            (ON_SUSPECT, "kick"),
            (BAN_DAYS, "2"),
        ]);
        assert!(rules.raises(Category::Movement) && !rules.raises(Category::Combat));
        let suspect = taken(State::Suspect, true, true);
        assert_eq!(rules.action(&suspect), Some(Action::Kick));
        assert_eq!(rules.action(&taken(State::Suspect, false, true)), None);
        let again = taken(State::Confirmed, false, true);
        let two_days = Some(Action::Ban(Some(2 * SECONDS_PER_DAY)));
        assert_eq!(rules.action(&again), two_days);
        assert_eq!(rules.action(&taken(State::Confirmed, false, false)), None);
    }

    #[test]
    fn a_softer_answer_at_a_confirmed_flag_is_the_owner_s() {
        let confirmed = taken(State::Confirmed, true, true);
        let kick = rules(&[(ON_CONFIRMED, "kick")]);
        assert_eq!(kick.action(&confirmed), Some(Action::Kick));
        assert_eq!(rules(&[(ON_CONFIRMED, "none")]).action(&confirmed), None);
    }

    #[test]
    fn a_resource_is_as_sure_as_the_owner_trusts_it() {
        let rules = rules(&[(TRUST_STRONG, "bank, shop"), (TRUST_PROOF, "shop")]);
        let mut signal = Signal {
            id: [0; 16],
            source: Source::Resource,
            code: 0,
            category: Category::Resource,
            level: Level::Proof,
            account: 0,
            seat: 0,
            connection: 0,
            at: 0,
            server_at: 0,
            count: 1,
            window_ms: 0,
            prevented: false,
            evidence: None,
            detector_version: 0,
            config_version: 0,
            context: Vec::new(),
        };
        assert_eq!(rules.cap(&signal, Some("bank")), Level::Strong);
        assert_eq!(rules.cap(&signal, Some("shop")), Level::Proof);
        assert_eq!(rules.cap(&signal, Some("other")), Level::Suspicion);
        signal.source = Source::Portal;
        assert_eq!(rules.cap(&signal, None), Level::Suspicion);
        signal.source = Source::ServerDetector;
        assert_eq!(rules.cap(&signal, None), Level::Proof);
    }

    #[test]
    fn every_category_has_its_setting_and_none_takes_off() {
        for category in Category::ALL {
            let name = format!("anticheat_category_{}", category_word(*category));
            assert!(
                SETTINGS.iter().any(|setting| setting.name == name),
                "{name}"
            );
        }
        for setting in SETTINGS {
            if let Takes::Choice(words) = setting.takes {
                assert!(!words.contains(&"off"), "{}", setting.name);
            }
        }
    }

    #[test]
    fn the_first_names_of_the_categories_are_skipped_with_the_new_one() {
        use crate::config::retired::{Fate, SETTINGS};
        for category in Category::ALL {
            let word = category_word(*category);
            let old = format!("anticheat_{word}");
            let found = SETTINGS.iter().find(|retired| retired.name == old);
            let now = format!("anticheat_category_{word} ");
            assert!(
                matches!(found.unwrap().fate, Fate::Note(note) if note.contains(&now)),
                "{old}"
            );
        }
    }
}
