// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A new build that does not read the server's files, does not come up, or cannot be put in
//! place: the server keeps running on the build it has.
use std::{fs, sync::atomic::Ordering, time::Instant};

use super::check::RETRY_EVERY;
use super::state::State;
use super::tests::*;
use super::trial::RUNS_FOR;
use super::*;

/// A server's folder with build 5 put in place of build 4.
fn updated() -> (Scratch, std::path::PathBuf, std::path::PathBuf) {
    let scratch = Scratch::new();
    let program = server_folder(&scratch);
    let updates = folder(&program);
    put(&updates, &program, 5, 4);
    (scratch, program, updates)
}

/// Puts `build` in place of build `this`.
fn put(updates: &Path, program: &Path, build: u64, this: u64) {
    let zip = linux_package(build);
    stage(updates, &release_of(build, &zip), &zip).unwrap();
    let placed = apply_staged(updates, program, Some(this)).unwrap();
    assert_eq!(placed, Some(build));
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn a_build_that_does_not_read_the_servers_files_never_takes_over_and_is_asked_again_later() {
    let (scratch, fake, reads) = (Scratch::new(), Fake::default(), Reads::default());
    fake.offer(5);
    *reads.wrong.lock().unwrap() = Some("[voice] has no key radus".into());
    let options = Options::default();
    let mut updates = updater_asking(&fake, options, BUILD_4, &scratch.0, reads.clone());
    let start = Instant::now();
    assert_eq!(updates.tick(start, Some(0)), Step::Wait);
    assert_eq!(updates.tick(start + RETRY_EVERY / 2, Some(0)), Step::Wait);
    assert_eq!(
        reads.asked.load(Ordering::SeqCst),
        1,
        "not asked every step"
    );
    // The owner corrected the file: the build takes over without another download.
    *reads.wrong.lock().unwrap() = None;
    let later = start + RETRY_EVERY;
    assert_eq!(updates.tick(later, Some(0)), Step::Restart(5));
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 1);
}

#[test]
fn a_build_staged_by_an_earlier_run_is_not_downloaded_again() {
    let (scratch, fake) = (Scratch::new(), Fake::default());
    fake.offer(5);
    for _ in 0..2 {
        let mut updates = updater(&fake, Options::default(), BUILD_4, &scratch.0);
        assert_eq!(updates.tick(Instant::now(), Some(1)), Step::Wait);
        assert_eq!(updates.staged(), Some(5));
    }
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 1);
}

#[test]
fn an_ordinary_start_is_no_trial() {
    let scratch = Scratch::new();
    let program = server_folder(&scratch);
    assert_eq!(begin(&folder(&program), &program, Some(4)), Start::Usual);
    assert_eq!(begin(&folder(&program), &program, None), Start::Usual);
}

#[test]
fn a_build_is_on_trial_until_it_has_run_for_a_while() {
    let (_scratch, program, updates) = updated();
    assert_eq!(begin(&updates, &program, Some(5)), Start::Trial);
    let build_5 = ThisBuild {
        build: Some(5),
        ..BUILD_4
    };
    let mut run = updater(&Fake::default(), Options::default(), build_5, &updates);
    let start = Instant::now();
    run.tick(start, Some(0));
    assert!(on_trial(&updates, Some(5)));
    run.tick(start + RUNS_FOR, Some(0));
    assert!(!on_trial(&updates, Some(5)));
    assert_eq!(begin(&updates, &program, Some(5)), Start::Usual);
}

#[test]
fn a_build_that_does_not_start_goes_back_to_the_one_before_until_a_newer_one_is_out() {
    let (_scratch, program, updates) = updated();
    let root = program.parent().unwrap();
    assert_eq!(begin(&updates, &program, Some(5)), Start::Trial);
    assert_eq!(go_back(&updates, &program, 5).unwrap(), Some(4));
    assert_eq!(read(&program), "program 4");
    assert_eq!(read(&root.join("LICENSE")), "license 4");
    assert_eq!(read(&updates.join("refused/romevi-server")), "program 5");
    assert_eq!(read(&root.join("secrets.toml")), "license_key = \"mine\"");
    // Build 4 starts as ever, and build 5 is neither downloaded nor put in place again.
    assert_eq!(begin(&updates, &program, Some(4)), Start::Usual);
    let fake = Fake::default();
    fake.offer(5);
    let mut run = updater(&fake, Options::default(), BUILD_4, &updates);
    let start = Instant::now();
    assert_eq!(run.tick(start, Some(0)), Step::Wait);
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 0);
    let zip = linux_package(5);
    stage(&updates, &release_of(5, &zip), &zip).unwrap();
    assert_eq!(waiting(&updates, Some(4)), None);
    assert_eq!(apply_staged(&updates, &program, Some(4)).unwrap(), None);
    // Build 6 is.
    fake.offer(6);
    let mut next = updater(&fake, Options::default(), BUILD_4, &updates);
    assert_eq!(next.tick(start, Some(0)), Step::Restart(6));
    assert_eq!(apply_staged(&updates, &program, Some(4)).unwrap(), Some(6));
    assert_eq!(begin(&updates, &program, Some(6)), Start::Trial);
}

#[test]
fn a_build_that_ends_twice_without_a_word_is_taken_back_at_the_third_start() {
    let (_scratch, program, updates) = updated();
    assert_eq!(begin(&updates, &program, Some(5)), Start::Trial);
    assert_eq!(begin(&updates, &program, Some(5)), Start::Trial);
    assert_eq!(begin(&updates, &program, Some(5)), Start::GoBack);
}

#[test]
fn a_start_that_failed_for_the_portal_does_not_count() {
    let (_scratch, program, updates) = updated();
    for _ in 0..4 {
        assert_eq!(begin(&updates, &program, Some(5)), Start::Trial);
        not_its_fault(&updates);
    }
}

#[test]
fn a_build_put_in_place_by_one_that_kept_no_state_is_on_trial_too() {
    let (_scratch, program, updates) = updated();
    fs::remove_file(updates.join("state.json")).unwrap();
    assert_eq!(begin(&updates, &program, Some(5)), Start::Trial);
    // The build before is not known by number, but its files are there.
    assert_eq!(go_back(&updates, &program, 5).unwrap(), None);
    assert_eq!(read(&program), "program 4");
}

#[test]
fn an_owner_who_went_back_by_hand_stays_until_a_newer_build_is_out() {
    let (_scratch, program, updates) = updated();
    begin(&updates, &program, Some(5));
    confirm(&updates, 5);
    fs::rename(updates.join("previous/romevi-server"), &program).unwrap();
    let fake = Fake::default();
    fake.offer(5);
    let mut run = updater(&fake, Options::default(), BUILD_4, &updates);
    assert_eq!(run.tick(Instant::now(), Some(0)), Step::Wait);
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 0);
    fake.offer(6);
    let mut next = updater(&fake, Options::default(), BUILD_4, &updates);
    assert_eq!(next.tick(Instant::now(), Some(0)), Step::Restart(6));
}

#[test]
fn another_server_of_the_folder_restarts_into_the_files_already_in_place() {
    let scratch = Scratch::new();
    let program = server_folder(&scratch);
    let updates = folder(&program);
    fs::create_dir_all(&updates).unwrap();
    let fake = Fake::default();
    fake.offer(5);
    // It began on build 4; its neighbour then put build 5 in place.
    let mut run = updater(&fake, Options::default(), BUILD_4, &updates);
    put(&updates, &program, 5, 4);
    assert_eq!(run.tick(Instant::now(), Some(0)), Step::Restart(5));
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 0);
    assert_eq!(apply_staged(&updates, &program, Some(4)).unwrap(), None);
    assert_eq!(read(&program), "program 5");
}

#[test]
fn a_build_that_cannot_be_put_in_place_leaves_the_old_one_whole_and_is_given_up() {
    let scratch = Scratch::new();
    let program = server_folder(&scratch);
    let updates = folder(&program);
    let zip = linux_package(5);
    for _ in 0..3 {
        stage(&updates, &release_of(5, &zip), &zip).unwrap();
        // No program in it: as if a virus scanner had taken it.
        fs::remove_file(updates.join("staged/romevi-server")).unwrap();
        assert!(apply_staged(&updates, &program, Some(4)).is_err());
        assert_eq!(read(&program), "program 4");
    }
    assert_eq!(
        State::read(&updates).stuck.map(|stuck| stuck.times),
        Some(3)
    );
    stage(&updates, &release_of(5, &zip), &zip).unwrap();
    assert_eq!(apply_staged(&updates, &program, Some(4)).unwrap(), None);
}

#[test]
fn the_new_programs_own_words_say_what_it_does_not_take() {
    // Any program that ends with an error stands in for one: this test's own, asked for a
    // command it does not know.
    let program = std::env::current_exe().unwrap();
    let fits = ConfigFits {
        config: "server.toml".into(),
    };
    assert!(fits.fits(&program).is_err());
    assert!(fits.fits(Path::new("no-such-program")).is_err());
}
