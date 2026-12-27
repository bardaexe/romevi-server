// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy's siren steps (`super::siren`): which natives, in which order.

use romevi_session::entity::status;

use super::siren::{PATTERN_FIRST, PATTERN_OFF, Step, steps, taken_back};

const ON: u16 = status::SIREN;
const MUTED: u16 = status::SIREN | status::SIREN_MUTED;

/// The game is never asked about the copy: the steps do not depend on it.
fn not_asked() -> bool {
    panic!("the game was asked whether the siren is on")
}

fn switched_on(muted: bool) -> Vec<Step> {
    vec![
        Step::Muted(muted),
        Step::WithoutDriver(true),
        Step::PastDriverCheck(true),
        Step::Switch(true),
        Step::Pattern(PATTERN_FIRST),
    ]
}

fn switched_off() -> Vec<Step> {
    vec![
        Step::Switch(false),
        Step::Pattern(PATTERN_OFF),
        Step::Muted(false),
        Step::WithoutDriver(false),
        Step::PastDriverCheck(false),
    ]
}

#[test]
fn a_siren_goes_on_with_the_overrides_first_and_the_switch_then_the_pattern() {
    assert_eq!(steps(Some(0), ON, not_asked), switched_on(false));
    assert_eq!(
        steps(Some(status::LIGHTS), MUTED, not_asked),
        switched_on(true)
    );
}

#[test]
fn its_sound_alone_changes_without_the_switch_written_again() {
    assert_eq!(steps(Some(ON), MUTED, not_asked), [Step::Muted(true)]);
    assert_eq!(steps(Some(MUTED), ON, not_asked), [Step::Muted(false)]);
    // The muted flag means nothing while the siren is off.
    assert_eq!(steps(Some(0), status::SIREN_MUTED, not_asked), []);
}

#[test]
fn a_siren_goes_off_then_gives_the_overrides_back() {
    assert_eq!(steps(Some(ON), 0, not_asked), switched_off());
    assert_eq!(
        steps(Some(MUTED), status::LIGHTS, not_asked),
        switched_off()
    );
}

#[test]
fn nothing_is_told_when_nothing_changed() {
    assert_eq!(steps(Some(ON), ON | status::LIGHTS, not_asked), []);
    assert_eq!(steps(Some(MUTED), MUTED, not_asked), []);
    assert_eq!(steps(Some(status::LIGHTS), 0, not_asked), []);
}

/// A new copy: on if its driver's is, off only if the game shows one (a car this game drove
/// before with its siren on), and nothing for a car with none.
#[test]
fn a_new_copy_is_told_only_what_differs_from_what_the_game_shows() {
    assert_eq!(steps(None, MUTED, not_asked), switched_on(true));
    assert_eq!(steps(None, 0, || true), switched_off());
    assert_eq!(steps(None, status::LIGHTS, || false), []);
}

#[test]
fn a_copy_let_go_with_its_siren_on_gets_the_overrides_back_and_keeps_its_switch() {
    let back = [
        Step::Muted(false),
        Step::WithoutDriver(false),
        Step::PastDriverCheck(false),
    ];
    assert_eq!(taken_back(Some(ON)), back);
    assert_eq!(taken_back(Some(MUTED)), back);
    assert_eq!(taken_back(Some(status::LIGHTS)), []);
    assert_eq!(taken_back(None), []);
}
