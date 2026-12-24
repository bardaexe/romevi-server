// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The overlay's links: the launcher is asked once a second (`social`) for the player's key, how
//! many messages wait, and the names of the running host's picture and input pipe, which are
//! opened here. The launcher starts the host when this asks it to.

use std::{
    collections::BTreeMap,
    fs::File,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};

use romevi_nui::{
    ipc,
    shm::Shared,
    social::{INPUT_PREFIX, PICTURE_PREFIX, ipc::Input, is_name},
};
use serde::Deserialize;

use super::club::{Settings, Social};
use crate::pages::dui::Memory;
use crate::platform::launcher::{self, Error, Request};

/// How often the launcher is asked, and how soon again after it did not answer while the player
/// waits for the overlay.
const ASK_EVERY: Duration = Duration::from_secs(1);
const ASK_AGAIN: Duration = Duration::from_millis(100);
/// How many asks in a row may fail before the launcher, and its host with it, counts as gone.
const LOST_AFTER: u32 = 5;
/// The host is started before it is asked for on a PC with this much memory: 16 GB, less what Windows
/// keeps from the count.
const AHEAD_MEMORY: u64 = 15 << 30;
/// One that does not come, or ends, is started ahead again this long after the last time ...
const AHEAD_AGAIN: Duration = Duration::from_secs(60);
/// ... and this often in a game run: one that keeps ending waits for the player's key.
const MAX_AHEAD: u32 = 4;
/// The most words waiting for the host: many seconds of input. A host that lets them pile up
/// has stopped reading.
const MAX_WAITING: usize = 4096;
/// The longest name of the key taken from the launcher, in characters.
const MAX_KEY_NAME: usize = 32;
/// The longest reason taken from the launcher, in characters.
const MAX_PROBLEM: usize = 200;
/// The virtual keys there are.
const KEYS: std::ops::RangeInclusive<u32> = 1..=254;

/// The launcher's answer.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Answer {
    key: u32,
    key_name: String,
    #[serde(default)]
    pad_buttons: u32,
    #[serde(default)]
    unread: u32,
    /// The player's overlay is the compact one.
    #[serde(default)]
    compact: bool,
    picture: Option<String>,
    input: Option<String>,
    problem: Option<String>,
    /// How often the player pressed a friend's Join in Discord while this game runs: when it grew, the
    /// overlay opens to show what comes of it. It never grows for a server.
    #[serde(default)]
    open: u64,
    /// The words of its opening (`crate::pages::opening`) in the player's language, by key, and
    /// whether they read from right to left. A launcher from before them sends none.
    #[serde(default)]
    text: BTreeMap<String, String>,
    #[serde(default)]
    rtl: bool,
}

impl Answer {
    /// The names of the running host's links; none while none runs, or for names that are not
    /// a host's.
    pub(super) fn names(&self) -> Option<Names> {
        let (picture, input) = (self.picture.as_ref()?, self.input.as_ref()?);
        (is_name(picture, PICTURE_PREFIX) && is_name(input, INPUT_PREFIX)).then(|| Names {
            picture: picture.clone(),
            input: input.clone(),
        })
    }

    pub(super) fn settings(&self) -> Settings {
        let default = Settings::default();
        let known = KEYS.contains(&self.key);
        Settings {
            key: if known { self.key } else { default.key },
            key_name: if known && !self.key_name.is_empty() {
                self.key_name.chars().take(MAX_KEY_NAME).collect()
            } else {
                default.key_name
            },
            pad_buttons: self.pad_buttons,
            unread: self.unread,
            compact: self.compact,
        }
    }

    pub(super) fn problem(&self) -> Option<String> {
        let words = self.problem.as_ref()?;
        Some(words.chars().take(MAX_PROBLEM).collect())
    }
}

/// The names one host's links are opened by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Names {
    picture: String,
    input: String,
}

/// One running host's links.
pub(super) struct Link {
    names: Names,
    /// Its picture, to read alone.
    pub(super) picture: Arc<Memory>,
    words: SyncSender<Input>,
    /// It does not read any more.
    broken: Arc<AtomicBool>,
}

impl Link {
    fn open(names: &Names) -> std::io::Result<Self> {
        let picture = Shared::open(&names.picture)?;
        let input = File::options().write(true).open(Path::new(&names.input))?;
        let (words, waiting) = sync_channel(MAX_WAITING);
        let broken = Arc::new(AtomicBool::new(false));
        let ended = Arc::clone(&broken);
        std::thread::Builder::new()
            .name("romevi-social-in".into())
            .spawn(move || {
                write(input, &waiting);
                ended.store(true, Ordering::Release);
            })?;
        Ok(Self {
            names: names.clone(),
            picture: Arc::new(Memory(picture)),
            words,
            broken,
        })
    }

    /// A link that ends in the test's hands.
    #[cfg(test)]
    pub(super) fn with(picture: Shared) -> (Self, Receiver<Input>) {
        let (words, heard) = sync_channel(MAX_WAITING);
        let names = Names {
            picture: String::new(),
            input: String::new(),
        };
        let link = Self {
            names,
            picture: Arc::new(Memory(picture)),
            words,
            broken: Arc::default(),
        };
        (link, heard)
    }

    /// Say `word` to the host. One that has stopped reading is given up: a key let go that is
    /// lost would stay down in it.
    pub(super) fn say(&self, word: Input) {
        if self.words.try_send(word).is_err() {
            self.broken.store(true, Ordering::Release);
        }
    }

    pub(super) fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Acquire)
    }
}

/// The words for the host written as they come, until it or the link is gone. On a thread of its
/// own: a host that is slow to read holds up neither the game's input nor its frames.
fn write(mut input: File, words: &Receiver<Input>) {
    crate::pages::host::raise_this_thread("the thread that talks to the overlay");
    while let Ok(word) = words.recv() {
        if ipc::write(&mut input, &word).is_err() {
            return;
        }
    }
}

/// The PC's memory in bytes; 0 when Windows does not say.
fn memory() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a structure of ours that says its own size.
    unsafe { GlobalMemoryStatusEx(&mut status) }.map_or(0, |()| status.ullTotalPhys)
}

/// When the host is started before the player asks for the overlay, so that their first press shows it at
/// once: as soon as the game draws, and again when it is gone.
struct Ahead {
    memory: u64,
    last: Option<Instant>,
    times: u32,
}

impl Ahead {
    fn new(memory: u64) -> Self {
        Self {
            memory,
            last: None,
            times: 0,
        }
    }

    /// Whether it is to be started at `now`, with the game's frame this size (nothing yet: 0) and a
    /// host that `runs` or not.
    fn due(&mut self, now: Instant, (width, height): (u32, u32), runs: bool) -> bool {
        let draws = width > 0 && height > 0;
        let rested = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= AHEAD_AGAIN);
        let enough = self.memory >= AHEAD_MEMORY && self.times < MAX_AHEAD;
        let due = draws && !runs && rested && enough;
        if due {
            self.last = Some(now);
            self.times += 1;
        }
        due
    }
}

/// The launcher is asked now.
static ASKS: AtomicBool = AtomicBool::new(false);

/// Start asking the launcher, for the whole game run or until it says it has no overlay.
pub(super) fn start(social: &'static Social) {
    if launcher::Link::of_game().is_err() || ASKS.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("romevi-social".into())
        .spawn(move || {
            crate::pages::host::raise_this_thread("the thread that asks for the overlay");
            run(social);
            ASKS.store(false, Ordering::Release);
        });
    if let Err(error) = spawned {
        ASKS.store(false, Ordering::Release);
        tracing::warn!("overlay: off: {error}");
    }
}

/// Each ask goes to the link the game has then: another launcher may have come.
fn run(social: &Social) {
    let counter = launcher::counter();
    let mut ahead = Ahead::new(memory());
    let mut failed = 0u32;
    loop {
        let asked = social.asked();
        let (width, height) = asked.size;
        let early = ahead.due(Instant::now(), asked.size, social.has_host());
        if early {
            tracing::info!("overlay: its host is started before it is asked for");
        }
        let request = Request::Social {
            start: asked.start || early,
            width,
            height,
        };
        let number = counter.fetch_add(1, Ordering::AcqRel) + 1;
        match launcher::Link::of_game()
            .and_then(|link| link.request(number, &request))
            .map(serde_json::from_value)
        {
            Ok(Ok(answer)) => {
                failed = 0;
                answered(social, &answer);
            }
            Ok(Err(error)) => {
                tracing::warn!("overlay: off: the launcher's answer is not understood: {error}");
                social.off();
                return;
            }
            Err(Error::Refused(reason)) => {
                tracing::info!("overlay: off: the launcher does not have it ({reason})");
                social.off();
                return;
            }
            Err(error) => {
                failed += 1;
                if failed == LOST_AFTER {
                    tracing::info!("overlay: the launcher does not answer ({error})");
                    social.set_link(None);
                    launcher::lost();
                }
            }
        }
        social.rest(if failed > 0 && asked.start {
            ASK_AGAIN
        } else {
            ASK_EVERY
        });
    }
}

/// The launcher's answer taken: the settings, and the host's links opened, or let go of.
pub(super) fn answered(social: &Social, answer: &Answer) {
    social.set_settings(answer.settings(), Instant::now());
    crate::pages::opening::set_words(answer.text.clone(), answer.rtl);
    social.pressed_elsewhere(answer.open, Instant::now());
    if let Some(problem) = answer.problem() {
        social.troubled(problem);
    }
    let names = answer.names();
    let known = social.known_link();
    if known.as_ref().map(|link| &link.names) == names.as_ref() {
        return;
    }
    let link = names.and_then(|names| match Link::open(&names) {
        Ok(link) => {
            tracing::info!("overlay: its host runs");
            Some(Arc::new(link))
        }
        // It ended meanwhile, or is not ready: the next answer says.
        Err(error) => {
            tracing::debug!("overlay: its host's links do not open: {error}");
            None
        }
    });
    if link.is_none() && known.is_some() {
        tracing::info!("overlay: its host is gone");
    }
    social.set_link(link);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer(value: serde_json::Value) -> Answer {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_a_host_s_own_names_are_opened() {
        let random = "ab".repeat(16);
        let names = |picture: String, input: String| {
            answer(json!({"key": 36, "keyName": "Home", "picture": picture, "input": input}))
                .names()
        };
        let (picture, input) = (
            format!("{PICTURE_PREFIX}{random}"),
            format!("{INPUT_PREFIX}{random}"),
        );
        assert!(names(picture.clone(), input.clone()).is_some());
        assert!(names(picture, r"\\.\pipe\other".into()).is_none());
        assert!(names("C:\\file".into(), input).is_none());
        let none = answer(json!({"key": 36, "keyName": "Home", "picture": null, "input": null}));
        assert!(none.names().is_none());
    }

    #[test]
    fn a_key_that_is_none_leaves_home() {
        let settings = |key: u32| {
            answer(json!({"key": key, "keyName": "End", "padButtons": 3, "unread": 2})).settings()
        };
        let end = settings(35);
        assert_eq!((end.key, end.key_name.as_str()), (35, "End"));
        assert_eq!((end.pad_buttons, end.unread), (3, 2));
        for nonsense in [0, 255, 90_000] {
            let kept = settings(nonsense);
            assert_eq!((kept.key, kept.key_name.as_str()), (0x24, "Home"));
        }
    }

    #[test]
    fn the_host_is_started_ahead_once_the_game_draws_and_again_when_it_is_gone() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        const FRAME: (u32, u32) = (1920, 1080);
        let mut ahead = Ahead::new(16 << 30);
        assert!(!ahead.due(at(0), (0, 0), false), "no window yet");
        assert!(ahead.due(at(1), FRAME, false));
        assert!(!ahead.due(at(2), FRAME, false), "it is on its way");
        assert!(!ahead.due(at(500), FRAME, true), "it runs");
        assert!(ahead.due(at(501), FRAME, false), "gone");
        assert!(ahead.due(at(561), FRAME, false) && ahead.due(at(621), FRAME, false));
        assert!(!ahead.due(at(9000), FRAME, false), "it keeps ending");
        assert!(
            !Ahead::new(8 << 30).due(at(1), FRAME, false),
            "little memory"
        );
    }

    #[test]
    fn a_host_that_stops_reading_is_given_up_and_no_word_is_lost_unnoticed() {
        let (link, heard) = Link::with(Shared::create_sized(1, 1).unwrap());
        for _ in 0..MAX_WAITING {
            link.say(Input::Wheel { delta: 1.0 });
        }
        assert!(!link.is_broken());
        link.say(Input::Wheel { delta: 1.0 });
        assert!(link.is_broken());
        drop(heard);
        let (link, heard) = Link::with(Shared::create_sized(1, 1).unwrap());
        drop(heard);
        link.say(Input::Wheel { delta: 1.0 });
        assert!(link.is_broken());
    }

    /// The links as the launcher's starting process makes them, opened by the names the launcher
    /// answers, and let go of when it says there are none.
    #[test]
    fn the_names_the_launcher_gives_lead_to_the_host_s_picture_and_input() {
        use romevi_nui::launch::social::{Links, await_game};
        let links = Links::new().unwrap();
        let social = Social::new();
        let given = |picture: Option<&str>, input: Option<&str>| {
            answer(json!({"key": 36, "keyName": "Home", "picture": picture, "input": input}))
        };
        answered(
            &social,
            &given(Some(&links.picture_name), Some(&links.input_name)),
        );
        let link = social.known_link().expect("both opened");
        assert!(links.picture.write(1, 1, true, &[1, 2, 3, 4]));
        assert!(link.picture.0.peek().is_some_and(|picture| picture.visible));
        link.say(Input::Shown { open: true });
        let host = File::from(links.input);
        assert!(await_game(&host));
        let word = ipc::read::<Input>(&mut std::io::BufReader::new(&host)).unwrap();
        assert_eq!(word, Some(Input::Shown { open: true }));
        // Said again: the same link stays.
        let same = given(Some(&links.picture_name), Some(&links.input_name));
        answered(&social, &same);
        assert!(Arc::ptr_eq(&link, &social.known_link().unwrap()));
        answered(&social, &given(None, None));
        assert!(social.known_link().is_none());
    }
}
