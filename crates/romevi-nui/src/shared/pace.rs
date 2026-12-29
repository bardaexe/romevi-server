// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When a host begins its next picture: with a frame the game presents.
//!
//! A page that moves is as smooth as the game when each presented frame shows it one even step
//! further. So while something on it moves, the host asks for a word with every frame presented
//! (`crate::shm::Shared::want_frames`), whoever presents it: the game, or whatever frame generation
//! the player has. It begins a picture with every one of them, or, where that is more than its limit,
//! with every second or third: an even step again, not a late one now and then. A page on which
//! nothing moves asks for nothing.
//!
//! **The game goes first.** Where the processor or the graphics card is short, fewer pictures are
//! made, a step at a time ([`Pace::judge`]): from every frame to every second one, and so on, not
//! under [`FEWEST`] a second. It takes two bad seconds to step down, and a quiet while with room to
//! spare to step up; an up that did not last makes the next wait longer.
//!
//! Nothing here reads the clock.

use std::time::{Duration, Instant};

/// Frames further apart than this are not one run of them: the game stood still, or this host did
/// not ask.
const APART: Duration = Duration::from_millis(100);
/// How much of the last interval goes into the one kept: one in this many.
const INTERVAL_WEIGHT: u32 = 8;
/// The rate held to is this much over the limit at most, so that a screen a little faster than the
/// limit gets every frame, not every second one.
const LIMIT_SLACK: f64 = 1.15;
/// A rate measured is this much too low at most.
const JITTER: f64 = 1.02;
/// Without a word of a frame the host goes on by itself, this many pictures a second.
pub const ALONE: u32 = 60;
/// However far the host is behind, no fewer pictures a second are begun because of it.
pub const FEWEST: u32 = 30;
/// Nor fewer than about this many only because the game leaves no processor idle, as an even movement
/// needs them; but for a page whose pictures cost more than [`MUCH`].
pub const FEWEST_BESIDE_A_GAME: u32 = 60;
/// More processors than this are too many to take from a game that leaves none idle.
const MUCH: f64 = 0.8;

/// How long is looked at before it is judged, and how many times in a row it must be bad.
const WINDOW: Duration = Duration::from_secs(1);
const BAD_WINDOWS: u32 = 2;
/// The host is short when this share of the frames were heard of late or found the card behind, ...
const LATE: f64 = 0.15;
/// ... or its loop is busy for this share of the time, ...
const BUSY: f64 = 0.85;
/// ... or the PC has less than this many processors idle while the host uses more than that many.
const IDLE: f64 = 0.75;
const USED: f64 = 0.25;
/// The same three, as they must be after a step up to take it.
const ROOM_LATE: f64 = 0.05;
const ROOM_BUSY: f64 = 0.7;
const ROOM_IDLE: f64 = 1.25;
/// How long a step down lasts at least; doubled when the step up after it did not last
/// [`LASTED`], up to the longest.
const HOLD: Duration = Duration::from_secs(5);
const LONGEST_HOLD: Duration = Duration::from_secs(80);
const LASTED: Duration = Duration::from_secs(15);

/// What the PC's processors did in the last while, in processors.
#[derive(Clone, Copy, Debug)]
pub struct Load {
    /// What this host used.
    pub used: f64,
    /// What nobody used.
    pub idle: f64,
}

/// What came of the frames of the time looked at.
#[derive(Clone, Debug, Default)]
struct Seen {
    since: Option<Instant>,
    frames: u32,
    late: u32,
    busy: Duration,
}

/// How often pictures are begun.
#[derive(Clone, Debug)]
pub struct Pace {
    /// The most pictures a second.
    limit: u32,
    /// The time between two presented frames; none before two came in a row.
    interval: Option<Duration>,
    /// When the last one came.
    last: Option<Instant>,
    /// Frames since the last picture was begun.
    since: u32,
    /// When the last picture was begun.
    begun: Option<Instant>,
    /// A picture is begun with one in this many frames at most, as the PC is short.
    slowed: u32,
    seen: Seen,
    bad: u32,
    /// When `slowed` last changed, how long it holds, and whether that was a step up.
    changed: Option<Instant>,
    hold: Duration,
    up: bool,
}

impl Pace {
    pub fn new(limit: u32) -> Self {
        Self {
            limit: limit.max(1),
            interval: None,
            last: None,
            since: 0,
            begun: None,
            slowed: 1,
            seen: Seen::default(),
            bad: 0,
            changed: None,
            hold: HOLD,
            up: false,
        }
    }

    /// At most `limit` pictures a second from now on.
    pub fn limit(&mut self, limit: u32) {
        self.limit = limit.max(1);
    }

    /// The game presented a frame at `at`, which the host's loop hears of at `now`: whether a picture
    /// is begun with it. A host that is not `ready` (the one before is not done, or nothing moves)
    /// begins the next with the first frame after it is.
    pub fn presented(&mut self, at: Instant, now: Instant, ready: bool) -> bool {
        let gone = self
            .last
            .replace(at)
            .map(|last| at.saturating_duration_since(last));
        match gone.filter(|gone| *gone < APART) {
            Some(gone) => {
                let before = self.interval.unwrap_or(gone);
                let interval = (before * (INTERVAL_WEIGHT - 1) + gone) / INTERVAL_WEIGHT;
                self.interval = Some(interval);
                // The loop is a whole frame behind.
                let waited = now.saturating_duration_since(at);
                self.seen.late += u32::from(waited > interval);
            }
            // The first of a run is never waited past, and what was before it says nothing.
            None => {
                self.since = u32::MAX;
                self.seen = Seen::default();
            }
        }
        self.seen.since.get_or_insert(now);
        self.seen.frames += 1;
        self.since = self.since.saturating_add(1);
        if !ready || self.since < self.each() {
            return false;
        }
        self.since = 0;
        true
    }

    /// How many presented frames there are to a picture.
    pub fn each(&self) -> u32 {
        self.least().max(self.slowed)
    }

    /// The same, for the limit alone.
    fn least(&self) -> u32 {
        let interval = self.interval.map_or(0.0, |time| time.as_secs_f64());
        if interval <= 0.0 {
            return 1;
        }
        let least = 1.0 / (f64::from(self.limit) * LIMIT_SLACK * interval);
        (least.ceil() as u32).max(1)
    }

    /// The most, so that there are `fewest` pictures a second.
    fn most(&self, fewest: u32) -> u32 {
        let interval = self.interval.map_or(1.0, |time| time.as_secs_f64());
        let most = JITTER / (f64::from(fewest) * interval.max(f64::EPSILON));
        (most.floor() as u32).max(self.least())
    }

    /// A picture was begun at `now`, and kept the host's loop for `took`.
    pub fn made(&mut self, now: Instant, took: Duration) {
        self.begun = Some(now);
        self.seen.busy += took;
    }

    /// A frame came while the pictures before were still on their way from the graphics card.
    pub fn late(&mut self) {
        self.seen.late += 1;
    }

    /// Whether [`Self::judge`] has something to look at by `now`.
    pub fn due(&self, now: Instant) -> bool {
        let long = |since: Instant| now.saturating_duration_since(since) >= WINDOW;
        self.seen.since.is_some_and(long)
    }

    /// Fewer pictures, or more again, by what the last while showed and the PC's `load` in it: the
    /// frames there are to a picture from now on, when that changed.
    pub fn judge(&mut self, now: Instant, load: Option<Load>) -> Option<u32> {
        let seen = std::mem::take(&mut self.seen);
        let since = seen.since.filter(|_| seen.frames > 0)?;
        let time = now.saturating_duration_since(since).as_secs_f64();
        let late = f64::from(seen.late) / f64::from(seen.frames);
        let busy = seen.busy.as_secs_f64() / time.max(f64::EPSILON);
        let each = self.each();
        let behind = late > LATE || busy > BUSY;
        let none_idle = |load: Load| load.idle < IDLE && load.used > USED;
        let short = behind || load.is_some_and(none_idle);
        let much = load.is_some_and(|load| load.used > MUCH);
        let most = self.most(if behind || much {
            FEWEST
        } else {
            FEWEST_BESIDE_A_GAME
        });
        self.bad = if short { self.bad + 1 } else { 0 };
        let changed = self.changed;
        let long =
            |time: Duration| changed.is_none_or(|at| now.saturating_duration_since(at) >= time);
        if self.up && !short && long(LASTED) {
            (self.up, self.hold) = (false, HOLD);
        }
        if self.bad >= BAD_WINDOWS {
            if each < most {
                if self.up {
                    self.hold = (self.hold * 2).min(LONGEST_HOLD);
                }
                return Some(self.turn(each + 1, now, false));
            }
            return None;
        }
        // More work by this much with one frame less between two pictures.
        let more = f64::from(each) / f64::from(each.saturating_sub(1).max(1));
        let room = late < ROOM_LATE
            && busy * more < ROOM_BUSY
            && load.is_none_or(|load| load.idle - load.used * (more - 1.0) > ROOM_IDLE);
        let more = self.slowed > self.least() && long(self.hold) && !short && room;
        more.then(|| self.turn(each - 1, now, true))
    }

    fn turn(&mut self, each: u32, now: Instant, up: bool) -> u32 {
        (self.slowed, self.bad, self.up) = (each, 0, up);
        self.changed = Some(now);
        each
    }

    /// From when on a picture may be begun without a frame's word, for a change that is no movement
    /// (a key typed, a word of the server's); none: at once.
    pub fn next(&self) -> Option<Instant> {
        let least = Duration::from_secs(1).div_f64(f64::from(self.limit) * LIMIT_SLACK);
        Some(self.begun? + least)
    }

    /// When a picture that waits since `asked` is begun without a word of a frame: the game is of a
    /// version that says none, or presents nothing now.
    pub fn alone(&self, asked: Instant) -> Instant {
        let told = self.last.is_some_and(|last| last + APART >= asked);
        let wait = if told {
            APART
        } else {
            Duration::from_secs(1) / ALONE.min(self.limit)
        };
        asked + wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHEAP: Duration = Duration::from_millis(2);
    /// A PC with room, and one whose processors the game fills.
    const ROOM: Load = Load {
        used: 0.6,
        idle: 4.0,
    };
    const SHORT: Load = Load {
        used: 0.6,
        idle: 0.3,
    };

    /// A game that presents `rate` frames a second to a host whose pictures cost `cost`.
    struct Run {
        pace: Pace,
        now: Instant,
        rate: u32,
        cost: Duration,
        load: Load,
    }

    impl Run {
        fn new(limit: u32, rate: u32) -> Self {
            Self {
                pace: Pace::new(limit),
                now: Instant::now(),
                rate,
                cost: CHEAP,
                load: ROOM,
            }
        }

        /// The frames of `seconds`: how many began a picture, and the most and fewest frames from
        /// one of them to the next.
        fn go(&mut self, seconds: u32) -> (u32, u32, u32) {
            let (mut pictures, mut most, mut fewest) = (0, 0, u32::MAX);
            let mut between = None;
            for _ in 0..self.rate * seconds {
                self.now += Duration::from_secs(1) / self.rate;
                between = between.map(|frames: u32| frames + 1);
                if self.pace.presented(self.now, self.now, true) {
                    self.pace.made(self.now, self.cost);
                    pictures += 1;
                    if let Some(frames) = between.replace(0) {
                        (most, fewest) = (most.max(frames), fewest.min(frames));
                    }
                }
                if self.pace.due(self.now) {
                    self.pace.judge(self.now, Some(self.load));
                }
            }
            (pictures, most, fewest)
        }
    }

    #[test]
    fn a_picture_begins_with_every_frame_up_to_the_limit() {
        let settled = |limit, rate| {
            let mut run = Run::new(limit, rate);
            run.go(1);
            run.go(1)
        };
        for rate in [30, 60, 90, 120, 144, 165] {
            assert_eq!(settled(144, rate), (rate, 1, 1));
        }
        // Over it, with every second one or third: evenly.
        assert_eq!(settled(144, 240), (120, 2, 2));
        assert_eq!(settled(144, 360), (120, 3, 3));
        assert_eq!(settled(60, 120), (60, 2, 2));
        assert_eq!(settled(60, 165), (55, 3, 3));
    }

    #[test]
    fn a_processor_that_is_short_gets_fewer_pictures_and_even_ones() {
        let mut run = Run::new(144, 120);
        assert_eq!(run.go(3).0, 360);
        run.load = SHORT;
        run.go(3);
        // Every second frame helped, and is kept to while there is no room for more.
        run.load.idle = 1.2;
        assert_eq!(run.go(60), (3600, 2, 2));
        // The other programs have ended.
        run.load = ROOM;
        run.go(2);
        assert_eq!(run.go(30), (3600, 1, 1));
    }

    #[test]
    fn beside_a_game_that_fills_the_processor_there_are_sixty_and_never_under_thirty() {
        for (rate, short, behind) in [
            (144, 72, 36),
            (120, 60, 30),
            (240, 60, 30),
            (60, 60, 30),
            (40, 40, 40),
            (25, 25, 25),
        ] {
            let mut run = Run::new(144, rate);
            run.load = SHORT;
            run.go(30);
            assert_eq!(run.go(10).0, short * 10, "{rate}");
            // And a loop that does not keep up at all.
            run.cost = Duration::from_millis(50);
            run.go(30);
            assert_eq!(run.go(10).0, behind * 10, "{rate}");
        }
    }

    /// As seen in the game: 76 presented frames a second, and a long list scrolled in Home.
    #[test]
    fn a_page_that_costs_much_beside_a_game_that_fills_the_processor_gets_half() {
        let mut run = Run::new(144, 76);
        run.load = Load {
            used: 1.6,
            idle: 0.1,
        };
        run.go(4);
        // It costs half as much then, and stays there.
        run.load = Load {
            used: 0.8,
            idle: 0.5,
        };
        assert_eq!(run.go(60), (38 * 60, 2, 2));
        // One that costs little keeps every frame.
        let mut run = Run::new(144, 76);
        run.load = SHORT;
        run.go(4);
        assert_eq!(run.go(10), (760, 1, 1));
    }

    #[test]
    fn it_does_not_go_up_and_down_all_the_time() {
        let mut run = Run::new(144, 120);
        let (mut changes, mut before) = (0, 1);
        // Room seems to be there each time, and is not once it is taken.
        for _ in 0..600 {
            run.load = if run.pace.each() == 1 { SHORT } else { ROOM };
            run.go(1);
            changes += u32::from(std::mem::replace(&mut before, run.pace.each()) != before);
        }
        assert!(changes <= 24, "{changes} in ten minutes");
        // One bad second is nothing.
        let mut run = Run::new(144, 120);
        run.go(2);
        run.load = SHORT;
        run.go(1);
        run.load = ROOM;
        assert_eq!(run.go(20), (2400, 1, 1));
    }

    #[test]
    fn a_loop_or_a_card_that_does_not_keep_up_gets_fewer() {
        let mut run = Run::new(144, 120);
        run.cost = Duration::from_millis(8);
        run.go(3);
        assert_eq!(run.go(5), (300, 2, 2));
        let mut run = Run::new(144, 120);
        for _ in 0..4 {
            (0..40).for_each(|_| run.pace.late());
            run.go(1);
        }
        assert!(run.pace.each() > 1);
    }

    #[test]
    fn a_host_that_got_no_processor_hears_of_many_frames_at_once_and_knows_their_rate() {
        let mut run = Run::new(144, 120);
        run.go(2);
        let every = Duration::from_secs(1) / 120;
        // Half a second of them, over and over.
        for _ in 0..8 {
            let heard = run.now + every * 60;
            for _ in 0..60 {
                run.now += every;
                run.pace.presented(run.now, heard, true);
            }
            if run.pace.due(heard) {
                run.pace.judge(heard, None);
            }
        }
        assert!((2..=3).contains(&run.pace.each()), "{}", run.pace.each());
        let interval = run.pace.interval.unwrap();
        assert!(interval.abs_diff(every) < Duration::from_micros(10));
    }

    #[test]
    fn frame_generation_going_on_or_off_is_followed() {
        let mut run = Run::new(144, 60);
        for (rate, pictures) in [(60, 60), (120, 120), (240, 120), (40, 40)] {
            run.rate = rate;
            run.go(1);
            assert_eq!(run.go(1).0, pictures, "{rate}");
        }
    }

    #[test]
    fn the_first_frame_after_a_rest_begins_one_at_once() {
        let mut run = Run::new(60, 240);
        run.go(1);
        let later = run.now + Duration::from_secs(9);
        assert!(run.pace.presented(later, later, true));
    }

    #[test]
    fn a_frame_the_host_was_not_ready_for_costs_one_frame_and_not_a_whole_round() {
        let mut run = Run::new(120, 240);
        run.go(2);
        let begun: Vec<bool> = (1..7)
            .map(|frame| {
                let now = run.now + Duration::from_secs(1) / 240 * frame;
                run.pace.presented(now, now, frame > 3)
            })
            .collect();
        assert_eq!(begun, [false, false, false, true, false, true]);
    }

    #[test]
    fn without_a_word_of_frames_it_goes_on_by_itself() {
        let start = Instant::now();
        let mut pace = Pace::new(144);
        assert_eq!(pace.alone(start), start + Duration::from_secs(1) / ALONE);
        // Told a moment ago: the next word is waited for longer, not for ever.
        pace.presented(start, start, true);
        assert_eq!(pace.alone(start), start + APART);
        let later = start + Duration::from_secs(1);
        assert_eq!(pace.alone(later), later + Duration::from_secs(1) / ALONE);
        assert_eq!(
            Pace::new(20).alone(start),
            start + Duration::from_millis(50)
        );
    }

    #[test]
    fn changes_that_are_no_movement_keep_to_the_limit_too() {
        let start = Instant::now();
        let mut pace = Pace::new(100);
        assert_eq!(pace.next(), None);
        pace.made(start, CHEAP);
        let next = pace.next().unwrap();
        assert!(
            next > start + Duration::from_millis(8) && next < start + Duration::from_millis(10)
        );
    }

    #[test]
    fn a_page_slowed_while_unseen_is_due_at_its_own_rate_once_it_is_seen_again() {
        let start = Instant::now();
        let mut pace = Pace::new(30);
        pace.limit(1);
        pace.made(start, CHEAP);
        let slow = pace.next().unwrap();
        assert!(slow > start + Duration::from_millis(800));
        // Seen again: the next picture is due a thirtieth of a second after the last, not a second.
        pace.limit(30);
        let next = pace.next().unwrap();
        let thirtieth = Duration::from_secs(1) / 30;
        // (A little sooner: the limit has its slack.)
        assert!(next <= start + thirtieth && next > start + thirtieth / 2);
    }
}
