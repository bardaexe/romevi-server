// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

const WHO: Who = Who::Account(7);

/// A signal numbered `number`, at `at` (Unix ms).
fn signal(number: u8, source: Source, category: Category, level: Level, at: u64) -> Signal {
    Signal {
        id: [number; 16],
        source,
        code: 1,
        category,
        level,
        account: 7,
        seat: 1,
        connection: 1,
        at,
        server_at: 0,
        count: 1,
        window_ms: 0,
        prevented: false,
        evidence: None,
        detector_version: 1,
        config_version: 1,
        context: Vec::new(),
    }
}

/// The states a movement flag goes through as `said` comes in, one minute apart.
fn states(said: &[(Source, Level)]) -> Vec<State> {
    let mut flags = Flags::default();
    said.iter()
        .zip(1u8..)
        .map(|((source, level), number)| {
            let at = u64::from(number) * 60_000;
            let signal = signal(number, *source, Category::Movement, *level, at);
            flags.take(WHO, &signal, Level::Proof);
            flags.of(WHO).first().map_or(State::Clean, |(_, f)| f.state)
        })
        .collect()
}

#[test]
fn signals_add_up_to_states() {
    use Level::{Note, Proof, Strong, Suspicion};
    use Source::{Admin, Client, Launcher, Resource, ServerDetector, ServerRule};
    use State::{Clean, Confirmed, Suspect, Watch};
    /// What is said, and the state after each.
    type Row<'a> = (&'a [(Source, Level)], &'a [State]);
    let table: &[Row] = &[
        (&[(ServerDetector, Note); 4], &[Clean; 4]),
        (&[(ServerDetector, Suspicion)], &[Watch]),
        (&[(ServerDetector, Strong)], &[Suspect]),
        (&[(ServerDetector, Proof)], &[Confirmed]),
        // The same side says it again: no surer than before.
        (&[(ServerDetector, Suspicion); 5], &[Watch; 5]),
        (
            &[(ServerDetector, Suspicion), (ServerRule, Suspicion)],
            &[Watch; 2],
        ),
        (&[(Client, Suspicion), (Launcher, Suspicion)], &[Watch; 2]),
        // Both sides do.
        (
            &[(ServerDetector, Suspicion), (Client, Suspicion)],
            &[Watch, Suspect],
        ),
        (
            &[(Launcher, Suspicion), (ServerRule, Suspicion)],
            &[Watch, Suspect],
        ),
        // A resource and an admin are neither side.
        (
            &[
                (Client, Suspicion),
                (Resource, Suspicion),
                (Admin, Suspicion),
            ],
            &[Watch; 3],
        ),
        // A state never falls with a lesser signal.
        (
            &[(ServerDetector, Proof), (Client, Suspicion), (Client, Note)],
            &[Confirmed; 3],
        ),
    ];
    for (said, expected) in table {
        assert_eq!(states(said), *expected, "{said:?}");
    }
}

#[test]
fn the_two_sides_count_together_only_close_in_time_and_in_one_category() {
    let mut flags = Flags::default();
    let server = signal(1, Source::ServerRule, Category::Combat, Level::Suspicion, 0);
    flags.take(WHO, &server, Level::Proof);
    let late = TOGETHER_MS + 1;
    let client = signal(2, Source::Client, Category::Combat, Level::Suspicion, late);
    let taken = flags.take(WHO, &client, Level::Proof).unwrap();
    assert_eq!(taken.flag.state, State::Watch);
    let other = signal(
        3,
        Source::ServerRule,
        Category::Entity,
        Level::Suspicion,
        late,
    );
    let taken = flags.take(WHO, &other, Level::Proof).unwrap();
    assert_eq!(taken.flag.state, State::Watch);
}

#[test]
fn a_source_is_no_surer_than_it_is_trusted() {
    let mut flags = Flags::default();
    let said = signal(1, Source::Resource, Category::Resource, Level::Proof, 5);
    let taken = flags.take(WHO, &said, Level::Suspicion).unwrap();
    assert_eq!(taken.flag.state, State::Watch);
    let said = signal(2, Source::Resource, Category::Resource, Level::Proof, 6);
    let taken = flags.take(WHO, &said, Level::Strong).unwrap();
    assert_eq!((taken.flag.state, taken.rose), (State::Suspect, true));
}

#[test]
fn a_repeated_signal_counts_once() {
    let mut flags = Flags::default();
    let said = signal(1, Source::Client, Category::Integrity, Level::Strong, 5);
    let taken = flags.take(WHO, &said, Level::Proof).unwrap();
    assert!(taken.rose && taken.again);
    assert_eq!(flags.take(WHO, &said, Level::Proof), None);
    let next = signal(2, Source::Client, Category::Integrity, Level::Strong, 9);
    let taken = flags.take(WHO, &next, Level::Proof).unwrap();
    assert!(!taken.rose && taken.again);
    assert_eq!(
        (taken.flag.count, taken.flag.first_at, taken.flag.last_at),
        (2, 5, 9)
    );
    let less = signal(3, Source::Client, Category::Integrity, Level::Suspicion, 9);
    assert!(!flags.take(WHO, &less, Level::Proof).unwrap().again);
}

#[test]
fn flags_fade_with_the_time_played_and_a_confirmed_one_stays() {
    let mut flags = Flags::default();
    let levels = [
        (Category::Movement, Level::Suspicion),
        (Category::Combat, Level::Strong),
        (Category::Entity, Level::Proof),
    ];
    for (number, (category, level)) in (1u8..).zip(levels) {
        let said = signal(number, Source::ServerDetector, category, level, 0);
        flags.take(WHO, &said, Level::Proof);
    }
    let almost = WATCH_FADES - Duration::from_secs(1);
    assert!(flags.played(WHO, almost).is_empty());
    assert_eq!(
        flags.played(WHO, Duration::from_secs(1)),
        [Category::Movement]
    );
    assert_eq!(flags.played(WHO, SUSPECT_FADES), [Category::Combat]);
    assert!(flags.played(WHO, SUSPECT_FADES * 100).is_empty());
    let left = flags.of(WHO);
    assert_eq!(left.len(), 1);
    assert_eq!(
        (left[0].0, left[0].1.state),
        (Category::Entity, State::Confirmed)
    );
    assert!(flags.played(Who::Account(8), SUSPECT_FADES).is_empty());
}

#[test]
fn clearing_forgets_one_category_or_all_and_a_seat_goes_with_its_player() {
    let mut flags = Flags::default();
    for (number, category) in (1u8..).zip([Category::Movement, Category::Combat]) {
        for who in [WHO, Who::Seat(3)] {
            let said = signal(number, Source::Admin, category, Level::Strong, 0);
            flags.take(who, &said, Level::Proof);
        }
    }
    assert_eq!(flags.clear(WHO, Some(Category::Combat)), [Category::Combat]);
    assert!(flags.clear(WHO, Some(Category::Combat)).is_empty());
    assert_eq!(flags.clear(WHO, None), [Category::Movement]);
    assert_eq!(flags.everyone().len(), 2, "the other's are their own");
    flags.forget_seat(3);
    assert!(flags.everyone().is_empty());
}

#[test]
fn every_word_reads_back() {
    for category in Category::ALL {
        assert_eq!(category_named(category_word(*category)), Some(*category));
    }
    for state in State::ALL {
        assert_eq!(State::named(state.word()), Some(state));
    }
    assert_eq!(category_named("Movement"), None);
}
