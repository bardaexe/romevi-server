// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::cell::Cell;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use romevi_nui::shm::Shared;
use romevi_nui::social::{PICTURE_CLOSED, PICTURE_COMPACT, PICTURE_OPEN, ipc::Input as Word};

use super::club::{DEFAULT_KEY, Settings};
use super::desk::Desk;
use super::link::Link;
use super::*;

/// Home, W, and the pad's two sticks pressed.
const HOME: u32 = DEFAULT_KEY;
const FORWARD: u32 = 0x57;
const STICKS: u32 = 0x3000;
const ENTER: u32 = 0x0d;
const ESCAPE: u32 = 0x1b;

#[derive(Default)]
struct Fake {
    moved: Cell<(i32, i32)>,
}

impl Desk for Fake {
    fn clipboard(&self) -> Option<String> {
        None
    }
    fn move_cursor(&self, right: i32, down: i32) {
        let (x, y) = self.moved.get();
        self.moved.set((x + right, y + down));
    }
    fn still(&self) -> bool {
        false
    }
}

/// The overlay with a host whose picture and words are in the test's hands.
struct Test {
    social: Social,
    start: Instant,
    desk: Fake,
}

impl Test {
    fn new() -> Self {
        let test = Self {
            social: Social::new(),
            start: Instant::now(),
            desk: Fake::default(),
        };
        let settings = Settings {
            pad_buttons: STICKS,
            ..Settings::default()
        };
        test.social.set_settings(settings, test.start);
        test
    }

    fn at(&self, ms: u64) -> Instant {
        self.start + Duration::from_millis(ms)
    }

    /// A host runs: its picture's memory, and what it hears.
    fn host(&self) -> (Arc<Link>, Receiver<Word>) {
        let (link, heard) = Link::with(Shared::create_sized(4, 4).unwrap());
        let link = Arc::new(link);
        self.social.set_link(Some(Arc::clone(&link)));
        (link, heard)
    }

    fn poll(&self, keys: &[u32], ms: u64) -> Share {
        self.poll_with(keys, Pad::default(), ms)
    }

    fn poll_with(&self, keys: &[u32], pad: Pad, ms: u64) -> Share {
        let poll = Poll {
            keys,
            front: true,
            pointer: (1, 1),
            size: (1280, 720),
            wheel: 0,
            pad,
        };
        self.social.poll(&poll, self.at(ms), &self.desk)
    }

    fn shown(&self, ms: u64) -> Option<Shown> {
        self.social.shown(self.at(ms), false)
    }

    /// What its place says at `ms`; none when it is not drawn.
    fn waits(&self, ms: u64) -> Option<State> {
        self.social
            .opening(self.at(ms))
            .map(|opening| opening.state)
    }

    /// Opened with Home, all the way down, nothing held.
    fn open(&self) -> (Arc<Link>, Receiver<Word>) {
        let (link, heard) = self.host();
        self.poll(&[HOME], 0);
        draws(&link, PICTURE_OPEN);
        assert!(self.shown(1).is_some());
        assert!(matches!(self.poll(&[], 2), Share::Overlay(_)));
        heard.try_iter().count();
        (link, heard)
    }
}

/// The host hands over a picture of `state`.
fn draws(link: &Link, state: u32) {
    link.picture.0.set_state(state);
    assert!(link.picture.0.write(1, 1, true, &[255; 4]));
}

fn rest() -> Share {
    Share::rest()
}

/// The first real run: the runtime's compilers filled the processor.
#[test]
fn a_slow_host_is_waited_for_and_opens_when_its_picture_comes() {
    let test = Test::new();
    test.social.without_a_launcher();
    test.poll(&[HOME], 0);
    assert_eq!(test.waits(10), Some(State::Launcher));
    test.social.set_settings(Settings::default(), test.at(3000));
    test.poll(&[], 11_000);
    assert_eq!(test.waits(11_000), Some(State::Host));
    let (link, heard) = test.host();
    for ms in [20_000, 60_000, 200_000] {
        assert_eq!(test.poll(&[FORWARD], ms), Share::Overlay(Cursor::Arrow));
        assert_eq!(test.waits(ms), Some(State::Page));
        assert!(test.shown(ms).is_none());
    }
    assert!(
        !heard
            .try_iter()
            .any(|word| matches!(word, Word::Key { .. })),
        "a page that is not there hears of no key"
    );
    draws(&link, PICTURE_OPEN);
    // It fades in over its place.
    test.shown(200_100);
    let half = test.shown(200_160).unwrap();
    assert!(half.share == 1.0 && half.over > 0.5 && half.over < 1.0);
    assert!(test.waits(200_160).is_some());
    assert_eq!(test.shown(200_300).map(|shown| shown.over), Some(1.0));
    assert_eq!(test.waits(200_300), None);
    assert!(matches!(test.poll(&[], 200_300), Share::Overlay(_)));
}

#[test]
fn a_slow_opening_is_stopped_by_the_key_and_fails_when_its_host_ends() {
    let test = Test::new();
    let opening = || super::lock(&test.social.overlay).rule.opening();
    let (link, _heard) = test.host();
    test.poll(&[HOME], 0);
    test.poll(&[], 30_000);
    test.poll(&[HOME], 30_100);
    assert!(!opening());
    draws(&link, PICTURE_OPEN);
    assert!(test.shown(30_200).is_none(), "its picture comes too late");
    assert!(test.waits(30_200).is_some(), "its place slides up");
    assert_eq!(test.waits(30_400), None);
    test.poll(&[], 40_000);
    link.picture.0.set_state(PICTURE_CLOSED);
    test.poll(&[HOME], 40_100);
    test.poll(&[], 41_000);
    test.social.set_link(None);
    test.poll(&[], 41_100);
    assert_eq!(test.waits(41_100), Some(State::Failed(Why::Ended)));
    // It stays, and Enter tries again.
    test.poll(&[], 90_000);
    assert_eq!(test.waits(90_000), Some(State::Failed(Why::Ended)));
    test.poll(&[ENTER], 90_010);
    assert!(opening());
    test.poll(&[ENTER], 90_020);
    assert_eq!(test.waits(90_020), Some(State::Host));
    assert!(test.social.asked().start);
}

#[test]
fn escape_stops_an_opening_and_the_game_does_not_hear_of_it() {
    let test = Test::new();
    test.poll(&[HOME], 0);
    test.poll(&[], 1000);
    assert_eq!(
        test.poll(&[ESCAPE], 1010),
        Share::Rest {
            keys: Some(vec![]),
            withheld: true
        }
    );
    assert_eq!(test.poll(&[], 1020), rest());
    assert_eq!(test.waits(1300), None);
    // Held since before the press: not this overlay's.
    test.poll(&[ESCAPE], 2000);
    test.poll(&[ESCAPE, HOME], 2010);
    test.poll(&[ESCAPE], 2020);
    assert!(test.waits(2020).is_some());
}

#[test]
fn the_compact_one_is_opened_in_its_own_shape() {
    let test = Test::new();
    let settings = Settings {
        compact: true,
        ..Settings::default()
    };
    test.social.set_settings(settings, test.at(0));
    let (link, _heard) = test.host();
    test.poll(&[HOME], 0);
    assert!(
        test.social
            .opening(test.at(10))
            .is_some_and(|opening| opening.compact)
    );
    draws(&link, PICTURE_COMPACT);
    assert_eq!(test.shown(20).map(|shown| shown.of), Some(PICTURE_COMPACT));
    // Unfolded by the player: the picture says so.
    draws(&link, PICTURE_OPEN);
    assert_eq!(test.shown(900).map(|shown| shown.of), Some(PICTURE_OPEN));
}

#[test]
fn a_press_in_discord_opens_it_once() {
    let test = Test::new();
    let (link, _heard) = test.host();
    let opening = || super::lock(&test.social.overlay).rule.opening();
    // What a launcher says first is old.
    test.social.pressed_elsewhere(3, test.at(0));
    assert!(!opening());
    test.social.pressed_elsewhere(4, test.at(1));
    assert!(opening());
    draws(&link, PICTURE_OPEN);
    assert!(test.shown(2).is_some());
    assert!(matches!(test.poll(&[HOME], 3), Share::Rest { .. }));
    // The same number again, and another launcher's smaller one.
    test.social.pressed_elsewhere(4, test.at(4));
    test.social.pressed_elsewhere(0, test.at(5));
    assert!(!opening());
    // Another launcher's first number, however great.
    test.social.without_a_launcher();
    test.social.pressed_elsewhere(9, test.at(6));
    assert!(!opening());
}

#[test]
fn home_opens_it_once_its_picture_is_there_and_home_closes_it() {
    let test = Test::new();
    let (link, heard) = test.host();
    draws(&link, PICTURE_CLOSED);
    assert_eq!(
        test.poll(&[HOME, FORWARD], 0),
        Share::Overlay(Cursor::Arrow)
    );
    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [
            Word::Resize {
                width: 1280,
                height: 720
            },
            Word::Shown { open: true }
        ]
    );
    // The page has not drawn for it: its place shows, and no toast over that.
    assert!(test.shown(8).is_none());
    assert_eq!(test.waits(8), Some(State::Page));
    draws(&link, PICTURE_OPEN);
    let shown = test.shown(16).unwrap();
    assert_eq!(
        (shown.of, shown.over, shown.fresh),
        (PICTURE_OPEN, 1.0, true)
    );
    assert!(shown.share > 0.0 && shown.share < 1.0);
    assert_eq!(
        test.poll(&[HOME, FORWARD], 20),
        Share::Overlay(Cursor::Arrow)
    );
    assert_eq!(test.shown(400).map(|shown| shown.share), Some(1.0));
    link.picture.0.set_cursor(Cursor::Text as u32);
    assert_eq!(test.poll(&[], 400), Share::Overlay(Cursor::Text));
    // Home again: the game has its input at once, but for Home itself.
    heard.try_iter().count();
    assert_eq!(
        test.poll(&[HOME, FORWARD], 408),
        Share::Rest {
            keys: Some(vec![]),
            withheld: true
        }
    );
    assert_eq!(
        heard.try_iter().collect::<Vec<_>>(),
        [Word::Shown { open: false }]
    );
    assert_eq!(test.poll(&[], 416), rest());
    // Up it slides with the picture it had, whatever the page draws by now.
    draws(&link, PICTURE_CLOSED);
    let shown = test.shown(420).unwrap();
    assert_eq!((shown.of, shown.fresh), (PICTURE_OPEN, false));
    assert!(shown.share < 1.0);
}

#[test]
fn closed_it_draws_nothing_and_takes_nothing() {
    let test = Test::new();
    assert!(test.shown(0).is_none(), "no host");
    assert_eq!(test.poll(&[FORWARD], 0), rest());
    let (link, heard) = test.host();
    // Its host has a picture of the open overlay, or one with nothing on it: not drawn.
    draws(&link, PICTURE_OPEN);
    assert!(test.shown(8).is_none());
    link.picture.0.set_state(PICTURE_CLOSED);
    assert!(link.picture.0.write(1, 1, false, &[0; 4]));
    assert!(test.shown(16).is_none());
    // A number the game does not know.
    draws(&link, 77);
    assert!(test.shown(24).is_none());
    assert_eq!(test.poll(&[FORWARD, 1], 24), rest());
    assert_eq!(heard.try_iter().count(), 0, "the host hears of no key");
    // A toast: drawn, without a key or the mouse; not over a loading screen.
    draws(&link, PICTURE_CLOSED);
    assert_eq!(test.shown(32).map(|shown| shown.of), Some(PICTURE_CLOSED));
    assert!(test.social.shown(test.at(32), true).is_none());
    assert_eq!(test.poll(&[FORWARD, 1], 32), rest());
}

#[test]
fn it_opens_over_a_loading_screen() {
    let test = Test::new();
    let (link, _heard) = test.host();
    test.poll(&[HOME], 0);
    draws(&link, PICTURE_OPEN);
    assert!(test.social.shown(test.at(8), true).is_some());
}

#[test]
fn a_host_that_dies_gives_the_game_its_input_back_and_home_asks_for_another() {
    let test = Test::new();
    let (_link, heard) = test.open();
    assert!(!test.social.asked().start);
    test.poll(&[FORWARD], 500);
    // Its pipe breaks: the next word finds it out, and the poll after that is the game's.
    drop(heard);
    test.poll(&[], 508);
    assert!(matches!(test.poll(&[FORWARD], 516), Share::Rest { .. }));
    assert!(test.shown(516).is_none());
    assert_eq!(test.poll(&[], 524), rest(), "no key stays taken");
    // The launcher says it is gone; Home starts one, and its picture opens it.
    test.social.set_link(None);
    test.poll(&[HOME], 600);
    assert!(test.social.asked().start);
    let (link, _heard) = test.host();
    test.poll(&[], 700);
    assert!(!test.social.asked().start);
    draws(&link, PICTURE_OPEN);
    test.shown(708);
    assert!(test.shown(760).is_some());
    assert!(matches!(test.poll(&[], 716), Share::Overlay(_)));
}

#[test]
fn a_host_that_is_gone_as_the_launcher_says_closes_it_too() {
    let test = Test::new();
    let (_link, _heard) = test.open();
    test.social.set_link(None);
    assert!(matches!(test.poll(&[], 500), Share::Rest { .. }));
    assert!(test.shown(500).is_none());
}

#[test]
fn the_page_closes_it_and_an_old_asking_does_not() {
    let test = Test::new();
    let (link, _heard) = test.host();
    // Asked before it was opened (twice pressed Escape): nothing to do with this opening.
    link.picture.0.ask_close();
    test.poll(&[HOME], 0);
    draws(&link, PICTURE_OPEN);
    test.shown(1);
    assert!(matches!(test.poll(&[], 2), Share::Overlay(_)));
    link.picture.0.ask_close();
    assert!(matches!(test.poll(&[], 10), Share::Rest { .. }));
    assert_eq!(test.poll(&[], 18), rest());
}

#[test]
fn the_pad_opens_it_moves_the_cursor_and_the_game_waits_for_it_to_rest() {
    let test = Test::new();
    let (link, heard) = test.host();
    let sticks = Pad {
        buttons: STICKS,
        ..Pad::default()
    };
    test.poll_with(&[], sticks, 0);
    test.poll_with(&[], sticks, 500);
    draws(&link, PICTURE_OPEN);
    assert!(test.shown(501).is_some());
    let push = Pad {
        left_x: 1.0,
        ..Pad::default()
    };
    for ms in (508..=1508).step_by(8) {
        assert!(matches!(test.poll_with(&[], push, ms), Share::Overlay(_)));
    }
    let (right, down) = test.desk.moved.get();
    assert!(right > 500 && down == 0, "{right}, {down}");
    let scroll = Pad {
        right_y: -1.0,
        ..Pad::default()
    };
    heard.try_iter().count();
    test.poll_with(&[], scroll, 1516);
    assert!(
        heard
            .try_iter()
            .any(|word| matches!(word, Word::Wheel { delta } if delta < 0.0))
    );
    // Closed with a stick still pushed: the game waits for it.
    link.picture.0.ask_close();
    test.poll_with(&[], push, 1524);
    assert!(matches!(
        test.poll_with(&[], push, 1532),
        Share::Rest { withheld: true, .. }
    ));
    assert_eq!(test.poll(&[], 1540), rest());
}

#[test]
fn a_new_message_is_said_by_the_game_only_while_no_host_runs() {
    let test = Test::new();
    let unread = |unread| Settings {
        unread,
        ..Settings::default()
    };
    let words = |ms| test.social.notice(test.at(ms)).map(|[words, _]| words);
    assert_eq!(words(0), None);
    test.social.set_settings(unread(1), test.at(0));
    assert_eq!(words(1).as_deref(), Some("1 new message - Home"));
    assert_eq!(words(5000), None);
    test.social.set_settings(unread(1), test.at(6000));
    assert_eq!(words(6000), None, "said once");
    test.social.set_settings(unread(3), test.at(7000));
    assert_eq!(words(7000).as_deref(), Some("3 new messages - Home"));
    // Read elsewhere, and the next one with a host running: its own toast says it.
    test.social.set_settings(unread(0), test.at(20_000));
    let _host = test.host();
    test.social.set_settings(unread(1), test.at(21_000));
    assert_eq!(words(21_000), None);
}

#[test]
fn it_closes_as_a_switchs_cover_goes_up_and_opens_again_under_it() {
    let test = Test::new();
    let (link, heard) = test.open();
    test.social.cover(false, test.at(1000));
    assert!(matches!(test.poll(&[], 1000), Share::Overlay(_)));
    // The cover goes up: the input is the game's at once, its host hears, and it slides away.
    test.social.cover(true, test.at(1010));
    assert!(matches!(test.poll(&[], 1010), Share::Rest { .. }));
    assert!(
        heard
            .try_iter()
            .any(|word| word == Word::Shown { open: false })
    );
    assert!(test.shown(1020).is_some_and(|shown| !shown.fresh));
    draws(&link, PICTURE_CLOSED);
    assert!(
        test.shown(2000)
            .is_none_or(|shown| shown.of == PICTURE_CLOSED)
    );
    // Opened again under the cover, it stays while the cover is up and when it comes down.
    test.social.cover(true, test.at(3000));
    test.poll(&[HOME], 3000);
    draws(&link, PICTURE_OPEN);
    assert!(test.shown(3010).is_some());
    for (up, ms) in [(true, 3020), (false, 3030)] {
        test.social.cover(up, test.at(ms));
        assert!(matches!(test.poll(&[], ms), Share::Overlay(_)), "{up}");
    }
    // An opening under way when the next cover goes up is given up too.
    test.poll(&[HOME], 4000);
    test.poll(&[], 5000);
    test.poll(&[HOME], 5010);
    test.social.cover(true, test.at(5020));
    test.poll(&[HOME], 5020);
    assert!(!test.social.overlay.lock().unwrap().rule.wanted());
}

#[test]
fn an_opening_that_fails_says_why_until_it_is_closed() {
    let test = Test::new();
    test.poll(&[HOME], 0);
    assert_eq!(test.waits(0), Some(State::Host), "from the first frame on");
    test.social.troubled("it is not installed".into());
    let why = Some(State::Failed(Why::Said("it is not installed".into())));
    assert_eq!(test.waits(500), why);
    assert!(matches!(test.poll(&[], 60_000), Share::Overlay(_)));
    assert_eq!(test.waits(60_000), why);
    assert!(!test.social.overlay.lock().unwrap().rule.wanted());
    test.poll(&[ESCAPE], 60_010);
    assert_eq!(test.waits(60_100), why, "while it slides up");
    assert_eq!(test.waits(60_400), None);
    // Not opening: a problem is nobody's news.
    test.social.troubled("again".into());
    assert_eq!(test.waits(60_500), None);
}

#[test]
fn without_a_launcher_that_has_it_there_is_no_overlay_and_home_is_a_key() {
    let test = Test::new();
    test.social.off();
    assert_eq!(test.poll(&[HOME], 0), rest());
    assert!(test.shown(0).is_none() && test.social.notice(test.at(0)).is_none());
    assert_eq!(test.waits(0), None);
}

/// Every file of `folder` that names the overlay's module, by its path under `src`.
fn naming(folder: &Path, source: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            naming(&path, source, found);
        } else if std::fs::read_to_string(&path).is_ok_and(|text| text.contains("social::")) {
            let name = path.strip_prefix(source).unwrap();
            found.push(name.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// A server's orders, functions, events and pages come in through `net`, `ingame`, `natives`,
/// `world`, `gameui` and the pages' own files and host: none of them can say the overlay's name, so
/// none can open it, close it, read it or tell a script of it.
#[test]
fn nothing_a_server_reaches_names_the_overlay() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    naming(&source, &source, &mut found);
    found.retain(|name| !name.starts_with("pages/social/"));
    found.sort();
    assert_eq!(
        found,
        [
            "attach/input.rs",
            "attach/setup.rs",
            // The framework's own words over the game: of the overlay it uses how keys are read.
            "pages/card/mod.rs",
            "pages/card/table.rs",
            "pages/compose/draw.rs",
            "pages/compose/opening.rs",
            "pages/compose/opening_tests.rs",
            "pages/compose/overlay.rs",
            "pages/compose/overlay_tests.rs",
            "pages/notice.rs",
            "pages/opening/draw.rs",
            "pages/opening/layout.rs",
            "pages/opening/mod.rs",
            "pages/opening/paint.rs",
            "pages/opening/words.rs",
            "selfhost/companion/mod.rs",
            "selfhost/ring_card_tests.rs",
            "selfhost/ring_tests.rs",
        ]
    );
}

/// Where players and owners read: the programs' own words, the guides, the reference, the examples
/// and the skills. Comments and the design notes are ours.
const READ: [&str; 6] = [
    "crates",
    "docs/site",
    "docs/api",
    "examples",
    "tools/skills",
    "README.md",
];
const TEXTS: [&str; 6] = ["rs", "md", "toml", "json", "lua", "html"];

/// Every line under `path` that says `words` where it can be read, comments of the code left out.
fn saying(path: &Path, words: &str, found: &mut Vec<String>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap().flatten() {
            if entry.file_name() != "target" {
                saying(&entry.path(), words, found);
            }
        }
        return;
    }
    let kind = path.extension().and_then(|kind| kind.to_str());
    if !kind.is_some_and(|kind| TEXTS.contains(&kind)) {
        return;
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    for (number, line) in text.lines().enumerate() {
        let comment = kind == Some("rs") && line.trim_start().starts_with("//");
        let plain = line.to_lowercase().replace([' ', '-', '_'], "");
        if !comment && plain.contains(words) {
            found.push(format!("{}:{}", path.display(), number + 1));
        }
    }
}

/// The overlay's working name is another company's mark: nobody who plays or owns a server reads it.
#[test]
fn no_text_a_player_or_an_owner_reads_says_the_overlays_working_name() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for place in READ {
        saying(&root.join(place), concat!("social", "club"), &mut found);
    }
    assert!(found.is_empty(), "{found:#?}");
}
