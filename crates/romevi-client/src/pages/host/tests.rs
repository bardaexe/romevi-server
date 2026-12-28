// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::{
    cell::Cell,
    collections::VecDeque,
    sync::{atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

use romevi_link::nui_cache::Page;
use romevi_nui::ipc::ToHost;
use romevi_session::nui::UiIndex;
use romevi_session::resource::hash;

use super::builtin::{Builtin, remove_builtin};
use super::focus::{focused, picture, release_focus, released};
use super::holders::{Grip, Holder};
use super::input::{At, Drawn, ESCAPE, EscapeHold, Input, Polled, changes, kept_from_game};
use super::process::{Nui, Out, Shown};
use super::talk::{Waiting, callbacks, callbacks_waiting, pages, unload};
use super::watchdog::{
    ARRIVAL_WAIT, Arrivals, Backoff, Failure, Health, Heard, SETTLE, SETTLE_MOST, STARTING,
    answers, judge, rest, restart_for_network, settle, settle_on,
};

pub(super) fn input(keys: &[u32], x: i32, y: i32, wheel: i32, flags: u32) -> Input {
    Input {
        size: std::mem::size_of::<Input>() as u32,
        version: 1,
        keys: keys.as_ptr(),
        count: keys.len(),
        flags,
        x,
        y,
        width: 1280,
        height: 720,
        wheel,
        dpi: 96,
    }
}

#[test]
fn pages_get_the_input_only_while_they_have_the_focus() {
    let mut polled = Polled::default();
    let keys = [u32::from(b'A') | (u32::from('a') << 8), 1];
    // No focus: the size only. The key goes down later, while the page has the keyboard.
    assert_eq!(
        changes(
            &mut polled,
            &input(&keys[1..], 10, 20, 120, 0),
            &keys[1..],
            (false, false),
            At::Screen
        ),
        [ToHost::Resize {
            width: 1280,
            height: 720
        }]
    );
    // The keyboard without the mouse: keys, no pointer and no buttons.
    assert_eq!(
        changes(
            &mut polled,
            &input(&keys, 10, 20, 0, 0),
            &keys,
            (true, false),
            At::Screen
        ),
        [ToHost::Key {
            key: 65,
            down: true,
            text: Some("a".into())
        }]
    );
    // With the mouse: the pointer, the wheel and the button; the key is still held.
    assert_eq!(
        changes(
            &mut polled,
            &input(&keys, 10, 20, -120, 0),
            &keys,
            (true, true),
            At::Screen
        ),
        [
            ToHost::MouseMove { x: 10.0, y: 20.0 },
            ToHost::Wheel { delta: -100.0 },
            ToHost::MouseButton {
                button: 0,
                down: true
            },
        ]
    );
    // Unchanged: nothing to say.
    assert!(
        changes(
            &mut polled,
            &input(&keys, 10, 20, 0, 0),
            &keys,
            (true, true),
            At::Screen
        )
        .is_empty()
    );
    // The window is no longer in front: everything held is let go.
    assert_eq!(
        changes(
            &mut polled,
            &input(&keys, 11, 20, 0, 2),
            &keys,
            (true, true),
            At::Screen
        ),
        [
            ToHost::MouseButton {
                button: 0,
                down: false
            },
            ToHost::Key {
                key: 65,
                down: false,
                text: Some("a".into())
            },
        ]
    );
    // Focus lost: a key still down on the keyboard is not the page's.
    let mut polled = Polled::default();
    changes(
        &mut polled,
        &input(&keys, 1, 1, 0, 0),
        &keys,
        (true, true),
        At::Screen,
    );
    let released = changes(
        &mut polled,
        &input(&keys, 1, 1, 0, 0),
        &keys,
        (false, false),
        At::Screen,
    );
    assert_eq!(released.len(), 2);
    assert!(polled.held.is_empty());
}

#[test]
fn escape_held_five_seconds_lets_go_and_a_shorter_hold_starts_over() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut hold = EscapeHold::default();
    // Held from 0 with a page focused, polled every 8 ms: nothing at 4.9 s ...
    let mut ms = 0;
    while ms <= 4_900 {
        assert!(!hold.poll(true, true, at(ms)), "{ms} ms");
        ms += 8;
    }
    assert!(!hold.poll(true, true, at(4_999)));
    // ... at 5 s it lets go, once.
    assert!(hold.poll(true, true, at(5_000)));
    assert!(!hold.poll(true, true, at(5_008)));
    // Let go at 4.9 s: the next hold counts from its own start.
    let mut hold = EscapeHold::default();
    assert!(!hold.poll(true, true, at(0)));
    assert!(!hold.poll(true, true, at(4_900)));
    assert!(!hold.poll(false, true, at(4_908)));
    assert!(!hold.poll(true, true, at(5_000)));
    assert!(!hold.poll(true, true, at(9_999)));
    assert!(hold.poll(true, true, at(10_000)));
    // Without a page that has the focus, Escape is the game's: nothing is counted.
    let mut hold = EscapeHold::default();
    assert!(!hold.poll(true, false, at(0)));
    assert!(!hold.poll(true, false, at(6_000)));
    assert!(!hold.poll(true, true, at(6_008)));
    assert!(hold.poll(true, true, at(11_008)));
}

#[test]
fn the_key_that_opened_a_page_is_not_typed_into_it() {
    let mut polled = Polled::default();
    let t = 'T' as u32 | ('t' as u32) << 8;
    let h = 'H' as u32 | ('h' as u32) << 8;
    let mut poll = |keys: &[u32], keyboard: bool| {
        let words = changes(
            &mut polled,
            &input(keys, 1, 1, 0, 0),
            keys,
            (keyboard, false),
            At::Screen,
        );
        words
            .into_iter()
            .filter_map(|word| match word {
                ToHost::Key { key, down, .. } => Some((key, down)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(poll(&[t], false).is_empty());
    // The page has the keyboard now, the key is still down.
    assert!(poll(&[t], true).is_empty());
    assert_eq!(poll(&[t, h], true), [('H' as u32, true)]);
    assert_eq!(poll(&[], true), [('H' as u32, false)]);
    // Pressed again it is a letter like any other.
    assert_eq!(poll(&[t], true), [('T' as u32, true)]);
}

#[test]
fn a_key_a_page_had_stays_away_from_the_game_until_it_is_let_go() {
    let mut polled = Polled::default();
    let escape = [ESCAPE];
    // The page has the keyboard: nothing is kept (the page's focus takes it anyway).
    assert!(!kept_from_game(&mut polled, true, &[]));
    assert!(!kept_from_game(&mut polled, true, &escape));
    // Escape closed the page; the server let go of the focus while it is still down: the
    // game does not get it as a fresh press (its pause menu), nor does W pressed meanwhile.
    assert!(kept_from_game(&mut polled, false, &escape));
    assert!(kept_from_game(
        &mut polled,
        false,
        &[ESCAPE, u32::from(b'W')]
    ));
    // Escape let go: the game has the keyboard again, W included.
    assert!(!kept_from_game(&mut polled, false, &[u32::from(b'W')]));
    assert!(!kept_from_game(&mut polled, false, &escape));
    // Mouse buttons are the mouse's, never kept.
    assert!(!kept_from_game(&mut polled, true, &[1, 2]));
    assert!(!kept_from_game(&mut polled, false, &[1, 2]));
    // Nothing was held when the page let go: the game has it at once.
    assert!(!kept_from_game(&mut polled, true, &[]));
    assert!(!kept_from_game(&mut polled, false, &escape));
}

#[test]
fn without_a_host_nothing_is_shown_and_nothing_breaks() {
    // The host was never started in the test environment.
    let keys = [];
    let poll_input = input(&keys, 0, 0, 0, 0);
    // SAFETY: valid pointers for the call.
    assert_eq!(unsafe { super::input(&poll_input) }, 0);
    assert!(picture().is_none() && !focused());
    assert!(callbacks().is_empty() && pages().is_empty() && released().is_empty());
    assert!(!callbacks_waiting());
    release_focus();
    unload("hud");
    remove_builtin("__romevi-profile");
}

#[test]
fn callbacks_waiting_go_up_when_heard_and_down_when_taken() {
    let waiting = Waiting::default();
    assert!(!waiting.any());
    for _ in 0..3 {
        waiting.heard();
    }
    assert!(waiting.any());
    // Taken a few at a time, as the session takes them.
    waiting.taken(2);
    assert!(waiting.any());
    waiting.taken(1);
    assert!(!waiting.any());
    // More taken than counted (none can be): it stays at nothing.
    waiting.taken(4);
    assert!(!waiting.any());
    waiting.heard();
    assert!(waiting.any());
}

#[test]
fn pages_arriving_in_a_row_settle_once_they_stop_or_after_a_while() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    // Nothing arrived: nothing to wait for.
    let mut arrivals = Arrivals::default();
    assert!(!arrivals.waiting() && arrivals.settled(start));
    // Five pages, one a turn of the session, as a server's pages come after a join.
    for ms in [0, 40, 80, 120, 160] {
        arrivals.arrived(at(ms));
        assert!(arrivals.waiting() && !arrivals.settled(at(ms)));
    }
    assert!(!arrivals.settled(at(160) + SETTLE - Duration::from_millis(1)));
    assert!(arrivals.settled(at(160) + SETTLE));
    // Pages that never stop coming hold a start back only so long.
    let mut arrivals = Arrivals::default();
    let mut ms = 0;
    while at(ms) < start + SETTLE_MOST {
        arrivals.arrived(at(ms));
        assert!(!arrivals.settled(at(ms)));
        ms += 100;
    }
    arrivals.arrived(start + SETTLE_MOST);
    assert!(arrivals.settled(start + SETTLE_MOST));
}

#[test]
fn the_host_is_started_again_for_the_network_once_and_only_when_it_lacks_it() {
    let start = Instant::now();
    let mut arrivals = Arrivals::default();
    arrivals.arrived(start);
    let later = start + SETTLE;
    let up = Duration::from_secs(1);
    // A page lists sites, the host has no network, the pages stopped, the host runs.
    assert!(restart_for_network(true, false, &arrivals, true, up, later));
    // The host already has the network (it was started after the pages came): no
    // restart, however many pages that list sites arrive.
    assert!(!restart_for_network(true, true, &arrivals, true, up, later));
    // No page shown lists sites any more (they went).
    assert!(!restart_for_network(
        false, false, &arrivals, true, up, later
    ));
    // Nothing arrived that asks for it.
    assert!(!restart_for_network(
        true,
        false,
        &Arrivals::default(),
        true,
        up,
        later
    ));
    // Pages are still arriving: wait for the last of them.
    assert!(!restart_for_network(
        true, false, &arrivals, true, up, start
    ));
    // The host is still starting: not ended under way ...
    assert!(!restart_for_network(
        true,
        false,
        &arrivals,
        false,
        Duration::from_secs(2),
        later
    ));
    // ... unless it takes too long to.
    assert!(restart_for_network(
        true, false, &arrivals, false, STARTING, later
    ));
}

#[test]
fn a_start_waits_for_the_pages_and_keeps_the_other_words() {
    let (out, outbox) = mpsc::channel();
    let page = |name: &str| Out::Page(name.to_owned());
    // Queued before the start: two pages and a word for them.
    out.send(page("chat")).unwrap();
    out.send(Out::Say(ToHost::Focus {
        resource: "chat".into(),
        focus: true,
        cursor: false,
    }))
    .unwrap();
    out.send(page("hud")).unwrap();
    // Three more while it waits, one a turn. The clock is the test's own: a look that finds
    // nothing moves it on by ARRIVAL_WAIT, one that finds a page moves it to the page's time.
    let start = Instant::now();
    let clock = Cell::new(start);
    let mut later: VecDeque<(Instant, Out)> = [(60, "map"), (120, "phone"), (180, "bank")]
        .into_iter()
        .map(|(ms, name)| (start + Duration::from_millis(ms), page(name)))
        .collect();
    let mut backlog = VecDeque::new();
    let wait = || {
        let looked = clock.get() + ARRIVAL_WAIT;
        match later.front() {
            Some((at, _)) if *at <= looked => {
                clock.set((*at).max(clock.get()));
                Ok(later.pop_front().unwrap().1)
            }
            _ => {
                clock.set(looked);
                Err(mpsc::RecvTimeoutError::Timeout)
            }
        }
    };
    assert!(settle_on(
        &outbox,
        &mut backlog,
        Arrivals::default(),
        || clock.get(),
        wait
    ));
    // It waited for the last page (180 ms in) and the quiet after it.
    assert!(later.is_empty());
    assert!(clock.get() >= start + Duration::from_millis(180) + SETTLE);
    assert!(outbox.try_recv().is_err());
    // The pages are shown by the start itself; the word is kept for the host.
    assert_eq!(backlog.len(), 1);
    assert!(matches!(
        backlog.front(),
        Some(Out::Say(ToHost::Focus { resource, .. })) if resource == "chat"
    ));
    // Nothing arriving: no wait.
    let no_wait = || -> Result<Out, mpsc::RecvTimeoutError> { panic!("it waited") };
    assert!(settle_on(
        &outbox,
        &mut backlog,
        Arrivals::default(),
        Instant::now,
        no_wait
    ));
    assert!(settle(&outbox, &mut backlog, Arrivals::default()));
    // The game closed the pages.
    drop(out);
    assert!(!settle(&outbox, &mut backlog, Arrivals::default()));
}

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// What a host said: its last word `at` seconds after its start, its loop's last turn
/// `turned` seconds before that word, in `step`.
fn heard(words: &[(u64, u64, &str)]) -> Heard {
    let mut heard = Heard::default();
    for (at, turned, step) in words {
        heard.alive(secs(*at), turned * 1000, (*step).to_owned());
    }
    heard
}

#[test]
fn a_silent_host_and_a_stuck_loop_are_told_apart() {
    // Nothing yet: it has a minute.
    let quiet = Heard::default();
    assert_eq!(judge(&quiet, secs(59)), Health::Starting);
    assert!(
        matches!(judge(&quiet, secs(61)), Health::Stopped(why) if why.contains("said nothing"))
    );
    // It speaks, but its loop has not turned yet: a minute for that too.
    let starting = heard(&[(30, 30, "start")]);
    assert_eq!(judge(&starting, secs(30)), Health::Starting);
    let never = heard(&[(62, 62, "start")]);
    assert!(
        matches!(judge(&never, secs(62)), Health::Stopped(why) if why.contains("did not finish starting"))
    );
    // Up and turning.
    let running = heard(&[(1, 1, "start"), (2, 0, "rest")]);
    assert_eq!(running.up, Some(secs(2)));
    assert_eq!(
        judge(&running, secs(3)),
        Health::Running {
            age: Duration::ZERO
        }
    );
    // Words come, the loop is slow: still running, its age said (the log tells it).
    let slow = heard(&[(1, 1, "start"), (2, 0, "rest"), (10, 8, "paint")]);
    assert_eq!(judge(&slow, secs(10)), Health::Running { age: secs(8) });
    // Words come, the loop has not turned for over 20 s: stuck, in that step.
    let stuck = heard(&[(1, 1, "start"), (2, 0, "rest"), (23, 21, "read")]);
    assert_eq!(
        judge(&stuck, secs(23)),
        Health::Stopped("the host's main loop stopped for 21.0 s while read".into())
    );
    // No word at all for over 45 s: no processor time, or frozen whole; 44 s is not yet.
    let silent = heard(&[(1, 1, "start"), (2, 0, "spin")]);
    assert_eq!(
        judge(&silent, secs(46)),
        Health::Running {
            age: Duration::ZERO
        }
    );
    assert!(
        matches!(judge(&silent, secs(48)), Health::Stopped(why) if why.contains("no processor time") && why.contains("spin"))
    );
    // An older host says no step: its word is a turn, and only silence ends it.
    let older = heard(&[(1, 0, "")]);
    assert!(older.up.is_some());
    assert_eq!(
        judge(&older, secs(40)),
        Health::Running {
            age: Duration::ZERO
        }
    );
    // Words that cannot be read end it at once.
    let mut broken = running.clone();
    broken.broken = Some("line too long".into());
    assert!(
        matches!(judge(&broken, secs(3)), Health::Stopped(why) if why.contains("cannot be read"))
    );
}

#[test]
fn an_exit_before_the_first_turn_is_a_failed_start() {
    let early = Failure::exited(0xc000_0008, false, Duration::from_millis(1400));
    assert_eq!(
        early,
        Failure::EarlyExit {
            code: 0xc000_0008,
            after: Duration::from_millis(1400)
        }
    );
    let said = early.describe();
    assert!(said.starts_with("the host failed to start: it ended (code 0xc0000008: "));
    assert!(said.ends_with("1.4 s after its start, before its first turn"));
    assert_eq!(
        Failure::exited(0xc000_0005, true, secs(600)),
        Failure::Exit { code: 0xc000_0005 }
    );
    assert_eq!(
        Failure::Exit { code: 3 }.describe(),
        "the host ended (code 0x3)"
    );
}

#[test]
fn failures_make_the_next_start_wait_longer_and_a_long_run_clears_them() {
    let start = Instant::now();
    let at = |seconds: u64| start + secs(seconds);
    let mut backoff = Backoff::default();
    // Four failures: started again at once.
    for second in [0, 10, 20, 30] {
        assert_eq!(backoff.failed(at(second)), None);
    }
    // The fifth in ten minutes: a minute, then twice as long each time, up to five.
    assert_eq!(backoff.failed(at(40)), Some(secs(60)));
    assert_eq!(backoff.failed(at(110)), Some(secs(120)));
    assert_eq!(backoff.failed(at(240)), Some(secs(240)));
    assert_eq!(backoff.failed(at(490)), Some(secs(300)));
    // After the long waits the early failures are out of the window: started again at
    // once, until there are five in ten minutes again, which wait the longest.
    assert_eq!(backoff.failed(at(800)), None);
    assert_eq!(backoff.failed(at(810)), None);
    assert_eq!(backoff.failed(at(820)), Some(secs(300)));
    // A host that ran less than five minutes changes nothing ...
    backoff.ended(secs(299));
    assert_eq!(backoff.failed(at(1000)), Some(secs(300)));
    // ... one that ran five clears it all.
    backoff.ended(secs(300));
    assert_eq!(backoff.count(), 0);
    assert_eq!(backoff.failed(at(1400)), None);
    // Failures far apart never add up to a wait.
    let mut backoff = Backoff::default();
    for second in (0..20).map(|n| n * 200) {
        assert_eq!(backoff.failed(at(second)), None);
    }
}

#[test]
fn a_wait_keeps_the_words_for_the_pages_but_not_input() {
    let (out, outbox) = mpsc::channel();
    let mut backlog = VecDeque::from([Out::Say(ToHost::MouseMove { x: 1.0, y: 1.0 })]);
    out.send(Out::Say(ToHost::Key {
        key: 65,
        down: true,
        text: None,
    }))
    .unwrap();
    out.send(Out::Say(ToHost::Message {
        resource: "hud".into(),
        data: serde_json::json!({"health": 100}),
        view: None,
    }))
    .unwrap();
    out.send(Out::Page("hud".into())).unwrap();
    assert!(rest(&outbox, &mut backlog, Duration::ZERO));
    assert_eq!(backlog.len(), 1);
    assert!(matches!(
        backlog.front(),
        Some(Out::Say(ToHost::Message { resource, .. })) if resource == "hud"
    ));
    drop(out);
    assert!(!rest(&outbox, &mut backlog, secs(60)));
}

#[test]
fn a_builtin_page_lists_its_files_as_a_resource_page_would() {
    static PAGE: Builtin = Builtin {
        resource: "__romevi-test",
        files: &[("index.html", b"<p>hi</p>"), ("style.css", b"p{}")],
        sites: Vec::new,
        in_phone: false,
    };
    let ToHost::Page {
        resource,
        version,
        server,
        index,
    } = PAGE.message()
    else {
        panic!("not a page");
    };
    assert_eq!(
        (resource.as_str(), server.as_str()),
        ("__romevi-test", "romevi")
    );
    assert_eq!(version, hash(index.to_string().as_bytes()));
    // The host reads the index as it reads a resource's.
    let index = UiIndex::parse(index.to_string().as_bytes()).unwrap();
    assert_eq!(index.page.as_deref(), Some("index.html"));
    assert_eq!(index.file("style.css").unwrap().hash, hash(b"p{}"));
    assert_eq!(PAGE.read("index.html").unwrap(), b"<p>hi</p>");
    assert!(PAGE.read("other.js").is_none());
    assert!(index.sites.is_empty());
    // A page that reaches a site lists it, read each time it is shown.
    static STREAM: Builtin = Builtin {
        resource: "__romevi-stream",
        files: &[("index.html", b"<audio></audio>")],
        sites: || vec!["https://radio.example.com".to_owned()],
        in_phone: true,
    };
    let ToHost::Page { index, .. } = STREAM.message() else {
        panic!("not a page");
    };
    let index = UiIndex::parse(index.to_string().as_bytes()).unwrap();
    assert_eq!(index.sites, ["https://radio.example.com"]);
    // One for the phone is a page of a view, not one over the screen.
    assert_eq!(
        (index.page, index.dui_pages),
        (None, vec!["index.html".to_owned()])
    );
}

/// A [`Nui`] without a program, as if its host ran, and the words for it.
pub(super) fn stand_in() -> (Nui, mpsc::Receiver<Out>) {
    let (to_host, words) = mpsc::channel();
    let (_called, callbacks) = mpsc::channel();
    let picture = romevi_nui::shm::Shared::create_sized(1, 1).unwrap();
    let nui = Nui::new(picture, to_host, callbacks);
    nui.answers.store(true, Ordering::Release);
    (nui, words)
}

/// `resource`'s page is there.
pub(super) fn arrived(nui: &Nui, resource: &str) {
    let index = serde_json::json!({ "page": "a.html", "files": [
        { "path": "a.html", "size": 1, "hash": hash(b"a") }
    ] });
    let index = UiIndex::parse(index.to_string().as_bytes()).unwrap();
    let shown = Shown {
        page: Page::open(std::path::Path::new("pages"), resource, "1", index),
        server: "s1".into(),
        held: false,
    };
    nui.pages.lock().unwrap().insert(resource.into(), shown);
    nui.refocus();
}

/// `resource`'s page is given the keyboard and the mouse.
pub(super) fn given(nui: &Nui, resource: &str) {
    let page = Holder::Page(resource.into());
    nui.focus
        .holders
        .lock()
        .unwrap()
        .give(page, Grip::keys(true));
    nui.refocus();
}

/// Who has the input at a poll in which nothing is held.
fn holder(nui: &Nui) -> u32 {
    nui.poll(&input(&[], 1, 1, 0, 0), &[], OVER, Instant::now())
}

/// The pages over the screen are drawn.
const OVER: Drawn = Drawn {
    screen: true,
    world: None,
};

const BOTH: u32 = super::KEYBOARD | super::POINTER;

#[test]
fn a_page_that_is_not_there_or_is_left_out_holds_nothing() {
    let (nui, _words) = stand_in();
    given(&nui, "chat");
    assert_eq!(
        holder(&nui),
        0,
        "still on its way: the keys would go nowhere"
    );
    arrived(&nui, "chat");
    assert_eq!(holder(&nui), BOTH);
    assert!(matches!(
        nui.focus_again("chat"),
        Some(ToHost::Focus {
            focus: true,
            cursor: true,
            ..
        })
    ));
    // Its script never returned: it is left out.
    let held = |held| nui.pages.lock().unwrap().get_mut("chat").unwrap().held = held;
    held(true);
    nui.refocus();
    assert_eq!(holder(&nui), 0);
    assert!(nui.focus_again("menu").is_none());
}

#[test]
fn a_host_that_hangs_or_ends_gives_the_player_the_input_back_and_the_server_hears_of_its_end() {
    let (nui, words) = stand_in();
    arrived(&nui, "chat");
    given(&nui, "chat");
    assert_eq!(holder(&nui), BOTH);
    nui.answers.store(false, Ordering::Release);
    assert_eq!(holder(&nui), 0, "hung: the player has the game meanwhile");
    nui.answers.store(true, Ordering::Release);
    assert_eq!(holder(&nui), BOTH, "it turns again");
    words.try_iter().count();
    nui.take_back("its host ended", Instant::now());
    assert_eq!(holder(&nui), 0);
    assert_eq!(*nui.released.lock().unwrap(), ["chat"]);
    let word = words.try_iter().next();
    assert!(matches!(
        word,
        Some(Out::Say(ToHost::Focus { focus: false, .. }))
    ));
}

#[test]
fn a_host_takes_input_only_while_its_loop_turns() {
    let up = heard(&[(5, 0, "rest")]);
    assert!(answers(&up, secs(6)));
    assert!(!answers(&up, secs(10)), "silent");
    assert!(!answers(&heard(&[]), secs(1)), "not a word yet");
    assert!(
        !answers(&heard(&[(1, 1, "start")]), secs(1)),
        "still starting"
    );
    let stuck = heard(&[(5, 0, "rest"), (9, 4, "paint")]);
    assert!(!answers(&stuck, secs(9)));
}

/// While the player's own overlay is open, the pages get polls as of a window that is not in front
/// (`crate::attach`): this is all a page and its server can notice of it.
#[test]
fn a_page_keeps_its_focus_while_the_player_s_own_overlay_is_open_and_the_server_hears_nothing() {
    const NOT_IN_FRONT: u32 = 2;
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let (nui, words) = stand_in();
    arrived(&nui, "shop");
    given(&nui, "shop");
    let has_both = super::KEYBOARD | super::POINTER;
    let typed = [u32::from(b'A') | (u32::from('a') << 8), ESCAPE];
    assert_eq!(
        nui.poll(&input(&typed, 1, 1, 0, 0), &typed, OVER, start),
        has_both
    );
    words.try_iter().count();
    // Open for ten seconds, Escape held all the while: it is not the page's Escape.
    for ms in (8..10_000).step_by(8) {
        nui.poll(&input(&[], -1, -1, 0, NOT_IN_FRONT), &[], OVER, at(ms));
    }
    let heard: Vec<ToHost> = words
        .try_iter()
        .map(|out| match out {
            Out::Say(word) => word,
            _ => panic!("nothing but words of input"),
        })
        .collect();
    // The page's keys come up, as when the player goes to another window; its focus is not
    // spoken of, to it or to the server.
    assert!(
        heard
            .iter()
            .all(|word| matches!(word, ToHost::Key { down: false, .. })),
        "{heard:?}"
    );
    assert_eq!(heard.len(), 2);
    assert!(nui.released.lock().unwrap().is_empty());
    assert_eq!(
        nui.focus.holders.lock().unwrap().page("shop"),
        Some(Grip::keys(true))
    );
    // Closed: the page has the input as before.
    let answer = nui.poll(
        &input(&typed[..1], 1, 1, 0, 0),
        &typed[..1],
        OVER,
        at(10_000),
    );
    assert_eq!(answer, has_both);
    assert!(words.try_iter().count() > 0);
}

/// A page given the mouse alone (`Nui.SetFocus(player, false, true)`) hears the mouse and none of
/// the keys, and the poll says the game keeps the keyboard. Escape held still takes the mouse back.
#[test]
fn a_page_with_the_mouse_alone_leaves_the_keys_to_the_game_and_escape_held_takes_it_back() {
    let start = Instant::now();
    let (nui, words) = stand_in();
    arrived(&nui, "map");
    let mouse = Grip {
        keys: false,
        cursor: true,
    };
    nui.focus
        .holders
        .lock()
        .unwrap()
        .give(Holder::Page("map".into()), mouse);
    nui.refocus();
    words.try_iter().count();
    let walking = [u32::from(b'W') | (u32::from('w') << 8), super::LEFT_BUTTON];
    let answer = nui.poll(&input(&walking, 10, 20, 0, 0), &walking, OVER, start);
    assert_eq!(answer, super::POINTER);
    let heard: Vec<ToHost> = words
        .try_iter()
        .filter_map(|out| match out {
            Out::Say(word) => Some(word),
            _ => None,
        })
        .collect();
    assert!(heard.iter().any(|word| matches!(
        word,
        ToHost::MouseButton {
            button: 0,
            down: true
        }
    )));
    assert!(
        !heard.iter().any(|word| matches!(word, ToHost::Key { .. })),
        "{heard:?}"
    );
    assert!(matches!(
        nui.focus_again("map"),
        Some(ToHost::Focus {
            focus: false,
            cursor: true,
            ..
        })
    ));
    // Escape held: the mouse is taken back, and the server hears of it.
    let escape = [ESCAPE];
    let after = start + super::ESCAPE_HOLD;
    nui.poll(&input(&escape, 10, 20, 0, 0), &escape, OVER, start);
    assert_eq!(
        nui.poll(&input(&escape, 10, 20, 0, 0), &escape, OVER, after),
        0
    );
    assert_eq!(*nui.released.lock().unwrap(), ["map"]);
}
