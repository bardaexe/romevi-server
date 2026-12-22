// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' rules: a player's beats their bucket's, the later of two resources' wins, and
//! each goes with its resource, its player or its bucket.
use super::*;

const ONE: PlayerId = PlayerId::new(1);
const TWO: PlayerId = PlayerId::new(2);

#[test]
fn a_player_s_rule_beats_their_bucket_s() {
    let mut rules = Rules::default();
    assert!(rules.set("lobby", Scope::Bucket(3), "phone", Some(false)));
    assert!(rules.set("lobby", Scope::Bucket(3), "atms", Some(false)));
    assert!(rules.set("jobs", Scope::Player(ONE), "phone", Some(true)));
    let theirs = rules.for_player(ONE, 3);
    assert_eq!(theirs.get("phone"), Some(&true));
    assert_eq!(theirs.get("atms"), Some(&false));
    // Another player of the bucket has the bucket's; one elsewhere has none of it.
    assert_eq!(rules.for_player(TWO, 3).get("phone"), Some(&false));
    assert!(rules.for_player(TWO, 0).is_empty());
    assert_eq!(rules.for_player(ONE, 0).get("phone"), Some(&true));
    assert_eq!(rules.for_player(ONE, 0).get("atms"), None);
}

#[test]
fn the_later_of_two_resources_wins_and_the_earlier_comes_back() {
    let mut rules = Rules::default();
    let scope = Scope::Player(ONE);
    rules.set("first", scope, "phone", Some(false));
    assert!(rules.set("second", scope, "phone", Some(true)));
    assert_eq!(rules.of(scope).get("phone"), Some(&true));
    // The first sets it again: later now, so it wins.
    assert!(rules.set("first", scope, "phone", Some(false)));
    assert_eq!(rules.of(scope).get("phone"), Some(&false));
    // The same again changes nothing a game is told.
    assert!(!rules.set("first", scope, "phone", Some(false)));
    // Taken back: the second's rule counts again.
    assert!(rules.set("first", scope, "phone", None));
    assert_eq!(rules.of(scope).get("phone"), Some(&true));
    // Taking back a rule a resource never set changes nothing.
    assert!(!rules.set("third", scope, "phone", None));
    assert!(rules.set("second", scope, "phone", None));
    assert!(rules.of(scope).is_empty());
    assert!(rules.rules.is_empty(), "nothing is left behind");
}

#[test]
fn a_resource_s_rules_go_when_it_stops() {
    let mut rules = Rules::default();
    rules.set("lobby", Scope::Bucket(0), "phone", Some(false));
    rules.set("lobby", Scope::Player(ONE), "atms", Some(false));
    rules.set("jobs", Scope::Player(TWO), "atms", Some(false));
    rules.set("jobs", Scope::Player(ONE), "atms", Some(true));
    let changed = rules.stopped("jobs");
    // Player one's atms rule is the lobby's again; player two has none.
    assert_eq!(
        changed,
        BTreeSet::from([Scope::Player(ONE), Scope::Player(TWO)])
    );
    assert_eq!(rules.for_player(ONE, 0).get("atms"), Some(&false));
    assert_eq!(rules.for_player(TWO, 0).get("atms"), None);
    assert_eq!(rules.for_player(TWO, 0).get("phone"), Some(&false));
    assert!(rules.stopped("jobs").is_empty(), "nothing more of it");
    assert_eq!(
        rules.stopped("lobby"),
        BTreeSet::from([Scope::Bucket(0), Scope::Player(ONE)])
    );
    assert!(rules.rules.is_empty());
}

#[test]
fn a_scope_s_rules_go_with_its_player_or_its_bucket() {
    let mut rules = Rules::default();
    rules.set("lobby", Scope::Bucket(5), "phone", Some(false));
    rules.set("lobby", Scope::Player(ONE), "atms", Some(false));
    rules.forget(Scope::Player(ONE));
    assert_eq!(rules.for_player(ONE, 5).get("atms"), None);
    assert_eq!(rules.for_player(ONE, 5).get("phone"), Some(&false));
    rules.forget(Scope::Bucket(5));
    assert!(rules.for_player(ONE, 5).is_empty());
    assert!(rules.stopped("lobby").is_empty());
}
