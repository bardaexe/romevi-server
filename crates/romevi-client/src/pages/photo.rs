// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Photos of this game's frame for the server (`romevi_session::photo`, `player:TakePhoto`).
//!
//! The game takes one only while the player allows this server screenshots, as their launcher asked
//! them before the join (`crate::pages::permissions`), and refuses it otherwise, whatever the server
//! says. The order waits here ([`receive`]); the pages' drawing (`crate::pages::compose`) takes the next
//! frame as the game drew it, before anything of the server's or the framework's is drawn on
//! it, and hands the pixels back once the copy has run ([`captured`]). They are made RGBA and
//! scaled down to the width asked for ([`scaled`]), encoded as PNG off the game's threads, and
//! sent in parts ([`requests`], a few each time the session sends). One photo at a time; the
//! next order waits for it. Every photo taken is written in `framework.log`, and the launcher is told.
//!
//! An order with a camera is a photo from a place: allowed, refused and sent the same way, and taken
//! while the player keeps their view (`crate::pages::photo_hold`).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::packet::ToServer;
use romevi_session::permission::{Refusal, SCREENSHOTS};
use romevi_session::photo::{self, Ask, Failed, MAX_WHY};

use crate::pages::permissions::{self, Standing};

/// The most orders kept waiting; past it, the newest is refused.
const MOST_WAITING: usize = 16;
/// The most parts sent each time the session sends (about 1 MiB of PNG).
const PARTS_PER_SEND: usize = 8;
/// A pixel of a photo: RGBA, a byte each.
const PIXEL_BYTES: usize = 4;
/// The bits of a colour of a 10-bit pixel, and how many of them are dropped to make 8.
const TEN_BITS: u32 = 0x3FF;
const TEN_TO_EIGHT: u32 = 2;
/// Where green and blue start in a 10-bit pixel.
const GREEN_SHIFT: u32 = 10;
const BLUE_SHIFT: u32 = 20;
/// A photo's alpha: opaque.
const OPAQUE: u8 = 0xFF;

/// How the back buffer's pixels are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    /// Red, green, blue, alpha: a byte each.
    Rgba8,
    /// Blue, green, red, alpha: a byte each.
    Bgra8,
    /// Red, green and blue in 10 bits each, then 2 of alpha, little-endian.
    Rgb10A2,
}

#[derive(Default)]
struct State {
    /// Orders not yet taken.
    waiting: VecDeque<Ask>,
    /// Since when they wait for the launcher to say whether they are allowed.
    unsaid: Option<Instant>,
    /// The photo being taken or encoded.
    taking: Option<Ask>,
    /// What goes to the server, oldest first.
    outbox: VecDeque<ToServer>,
}

static STATE: Mutex<State> = Mutex::new(State {
    waiting: VecDeque::new(),
    unsaid: None,
    taking: None,
    outbox: VecDeque::new(),
});

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    work(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The server's photo orders, from the session's thread: they wait for a frame ([`next`]).
pub(crate) fn receive(orders: &[Order]) {
    receive_unless(orders, crate::pages::compose::takes_nothing());
}

/// The same; `impossible` is why this game takes no photo at all, if it takes none.
fn receive_unless(orders: &[Order], impossible: Option<&str>) {
    for order in orders {
        if let Order::Photo(ask) = order {
            with(|state| {
                if let Some(why) = impossible {
                    fail(state, ask.id, why);
                } else if state.waiting.len() < MOST_WAITING {
                    state.waiting.push_back(ask.clone());
                } else {
                    fail(state, ask.id, "too many photos were asked for at once");
                }
            });
        }
    }
}

/// The player does not allow screenshots, for `refusal`: no photo of this server's goes out any more,
/// not one that waits for its frame, was just taken or is being sent.
pub(crate) fn taken_back(refusal: Refusal) {
    with(|state| {
        state.unsaid = None;
        let mut gone: Vec<u64> = state.waiting.drain(..).map(|ask| ask.id).collect();
        // The one under way ends once it is encoded.
        gone.extend(state.taking.take().map(|ask| ask.id));
        let sending = |said: &ToServer| match said {
            ToServer::PhotoPart(part) => Some(part.id),
            _ => None,
        };
        gone.extend(state.outbox.iter().filter_map(sending));
        state.outbox.retain(|said| sending(said).is_none());
        gone.sort_unstable();
        gone.dedup();
        for id in gone {
            fail(state, id, &refusal.words(SCREENSHOTS));
        }
    });
}

fn fail(state: &mut State, id: u64, why: &str) {
    state.outbox.push_back(ToServer::PhotoFailed(Failed {
        id,
        why: why.chars().take(MAX_WHY).collect(),
    }));
}

/// For the pages' drawing, at a present: the photo to take now, if one waits, the player allows it
/// and none is under way. It is under way until [`captured`] or [`failed`].
pub(crate) fn next() -> Option<Ask> {
    if !waiting() {
        return None;
    }
    with(|state| {
        state.taking = state.waiting.pop_front();
        state.taking.clone()
    })
}

/// How long a photo waits for a launcher that has not said whether it is allowed: one that comes much
/// later nobody expects any more.
const LAUNCHER_PATIENCE: Duration = Duration::from_secs(10);

/// Whether [`next`] would give a photo to take. Orders the player does not allow are refused here; while
/// the launcher has not said, they wait for [`LAUNCHER_PATIENCE`].
pub(crate) fn waiting() -> bool {
    waiting_at(Instant::now())
}

fn waiting_at(now: Instant) -> bool {
    if !with(|state| state.taking.is_none() && !state.waiting.is_empty()) {
        return false;
    }
    match permissions::standing(SCREENSHOTS) {
        Standing::Allowed => {
            with(|state| state.unsaid = None);
            true
        }
        Standing::Unknown => {
            let since = with(|state| *state.unsaid.get_or_insert(now));
            if now.saturating_duration_since(since) >= LAUNCHER_PATIENCE {
                taken_back(Refusal::NoLauncher);
            }
            false
        }
        Standing::Refused(why) => {
            taken_back(why);
            false
        }
    }
}

/// The photo under way could not be taken.
pub(crate) fn failed(id: u64, why: &str) {
    tracing::info!("photo: the server's photo {id} was not taken: {why}");
    with(|state| {
        fail(state, id, why);
        if state.taking.as_ref().is_some_and(|ask| ask.id == id) {
            state.taking = None;
        }
    });
}

/// The frame of photo `ask`, read back: its rows, `pitch` bytes apart. Made a PNG on a thread of
/// its own, then sent.
pub(crate) fn captured(ask: Ask, frame: Frame) {
    let id = ask.id;
    let spawned = std::thread::Builder::new()
        .name("romevi-photo".into())
        .spawn(move || encoded(&ask, &frame));
    if spawned.is_err() {
        failed(id, "the photo could not be encoded");
    }
}

/// A frame read back: its size, its layout and its rows.
pub(crate) struct Frame {
    pub width: u32,
    pub height: u32,
    pub pitch: usize,
    pub layout: Layout,
    pub rows: Vec<u8>,
}

fn encoded(ask: &Ask, frame: &Frame) {
    let (width, height, rgba) = scaled(frame, ask.width);
    let parts = png(width, height, &rgba)
        .and_then(|png| photo::parts(ask.id, width, height, &png).ok_or("the photo is too large"));
    match parts {
        Ok(parts) => {
            tracing::info!(
                "photo: the server's photo {} was taken ({width} by {height})",
                ask.id
            );
            with(|state| {
                // Taken back meanwhile.
                if state
                    .taking
                    .as_ref()
                    .is_none_or(|taking| taking.id != ask.id)
                {
                    return;
                }
                permissions::took_screenshot();
                state
                    .outbox
                    .extend(parts.into_iter().map(ToServer::PhotoPart));
                state.taking = None;
            });
        }
        Err(why) => failed(ask.id, why),
    }
}

/// `frame` as RGBA, opaque, scaled down by a whole step to at most `most_width` wide.
pub(crate) fn scaled(frame: &Frame, most_width: u32) -> (u32, u32, Vec<u8>) {
    let step = frame.width.div_ceil(most_width.max(1)).max(1);
    let (width, height) = ((frame.width / step).max(1), (frame.height / step).max(1));
    let mut rgba = Vec::with_capacity(width as usize * height as usize * PIXEL_BYTES);
    for y in 0..height {
        let row = (y * step) as usize * frame.pitch;
        for x in 0..width {
            let at = row + (x * step) as usize * PIXEL_BYTES;
            let Some(pixel) = frame.rows.get(at..at + PIXEL_BYTES) else {
                rgba.extend_from_slice(&[0, 0, 0, OPAQUE]);
                continue;
            };
            rgba.extend_from_slice(&rgba_of(frame.layout, pixel));
        }
    }
    (width, height, rgba)
}

/// One pixel of the back buffer, laid out as `layout`, as RGBA.
pub(crate) fn rgba_of(layout: Layout, pixel: &[u8]) -> [u8; PIXEL_BYTES] {
    match layout {
        Layout::Rgba8 => [pixel[0], pixel[1], pixel[2], OPAQUE],
        Layout::Bgra8 => [pixel[2], pixel[1], pixel[0], OPAQUE],
        Layout::Rgb10A2 => {
            let word = u32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
            let eight = |shift: u32| (((word >> shift) & TEN_BITS) >> TEN_TO_EIGHT) as u8;
            [eight(0), eight(GREEN_SHIFT), eight(BLUE_SHIFT), OPAQUE]
        }
    }
}

/// `rgba` (`width` x `height`) as a PNG file.
fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let written = encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(rgba));
    written.map_err(|_| "the photo could not be encoded")?;
    Ok(bytes)
}

/// What goes to the server now: a few parts at a time.
pub(crate) fn requests() -> Vec<ToServer> {
    with(|state| {
        let count = state.outbox.len().min(PARTS_PER_SEND);
        state.outbox.drain(..count).collect()
    })
}

/// The session ended: what was asked of this game is forgotten.
pub(crate) fn clear() {
    with(|state| *state = State::default());
}

/// The tests that ask for photos, one at a time: the orders are the process's own.
#[cfg(test)]
pub(crate) static SERIAL: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(layout: Layout, pixel: [u8; 4], width: u32, height: u32) -> Frame {
        let pitch = (width as usize * PIXEL_BYTES).next_multiple_of(256);
        let mut rows = vec![0; pitch * height as usize];
        for y in 0..height as usize {
            for x in 0..width as usize {
                rows[y * pitch + x * 4..y * pitch + x * 4 + 4].copy_from_slice(&pixel);
            }
        }
        Frame {
            width,
            height,
            pitch,
            layout,
            rows,
        }
    }

    #[test]
    fn a_frame_is_made_rgba_and_scaled_down_by_whole_steps() {
        let (width, height, rgba) = scaled(&frame(Layout::Bgra8, [1, 2, 3, 0], 100, 50), 40);
        // 100 wide in at most 40: every third pixel.
        assert_eq!((width, height), (33, 16));
        assert_eq!(&rgba[..4], [3, 2, 1, OPAQUE]);
        assert_eq!(rgba.len(), 33 * 16 * 4);
        let (_, _, rgba) = scaled(&frame(Layout::Rgba8, [9, 8, 7, 0], 4, 4), 1280);
        assert_eq!(&rgba[..4], [9, 8, 7, OPAQUE]);
        // 10 bits a colour: red full, green half, blue none.
        let word: u32 = 0x3FF | (0x200 << 10);
        let (_, _, rgba) = scaled(&frame(Layout::Rgb10A2, word.to_le_bytes(), 2, 2), 1280);
        assert_eq!(&rgba[..4], [0xFF, 0x80, 0, OPAQUE]);
    }

    fn order(id: u64) -> Order {
        Order::Photo(Ask {
            id,
            width: 64,
            camera: None,
        })
    }

    fn picture() -> Frame {
        frame(Layout::Rgba8, [5, 5, 5, 0], 128, 72)
    }

    /// Holds the orders and what is allowed for one test, the screenshots `allowed` or refused.
    fn alone(allowed: bool) -> [std::sync::MutexGuard<'static, ()>; 2] {
        let one = [&SERIAL, &permissions::tests::ALONE]
            .map(|lock| lock.lock().unwrap_or_else(|e| e.into_inner()));
        clear();
        permissions::clear();
        let kinds: &[&str] = if allowed { &[SCREENSHOTS] } else { &[] };
        permissions::tests::heard(kinds, &[SCREENSHOTS]);
        one
    }

    fn refused(sent: &[ToServer], ids: &[u64], why: Refusal) {
        assert_eq!(sent.len(), ids.len(), "{sent:?}");
        for (said, id) in sent.iter().zip(ids) {
            assert!(
                matches!(said, ToServer::PhotoFailed(f)
                    if f.id == *id && f.why == why.words(SCREENSHOTS)),
                "{said:?}"
            );
        }
    }

    #[test]
    fn a_photo_the_player_does_not_allow_is_refused_and_no_frame_is_taken() {
        let _alone = alone(false);
        receive(&[order(3), order(4)]);
        assert!(!waiting() && next().is_none(), "no frame is looked at");
        refused(&requests(), &[3, 4], Refusal::NotAllowed);
        // The game just came to the server: the order waits for the launcher's word.
        permissions::clear();
        receive(&[order(5)]);
        assert!(!waiting() && requests().is_empty());
        permissions::tests::heard(&[], &[]);
        refused(&requests(), &[5], Refusal::NotAsked);
        // A launcher that never says it: the photo is not taken much later.
        permissions::clear();
        receive(&[order(6)]);
        let start = Instant::now();
        assert!(!waiting_at(start) && !waiting_at(start + LAUNCHER_PATIENCE / 2));
        assert!(with(|state| state.outbox.is_empty()));
        assert!(!waiting_at(start + LAUNCHER_PATIENCE));
        refused(&requests(), &[6], Refusal::NoLauncher);
        clear();
        permissions::clear();
    }

    #[test]
    fn a_game_without_its_drawing_refuses_at_once_and_says_why() {
        let _alone = alone(true);
        receive_unless(&[order(8)], Some("no drawing"));
        assert!(!waiting(), "nothing waits for a frame that never comes");
        assert!(
            matches!(&requests()[..], [ToServer::PhotoFailed(f)] if f.id == 8 && f.why == "no drawing")
        );
        clear();
        permissions::clear();
    }

    #[test]
    fn a_yes_taken_back_stops_every_photo_not_sent_yet() {
        let _alone = alone(true);
        receive(&[order(1), order(2), order(3)]);
        encoded(&next().unwrap(), &picture());
        let second = next().unwrap();
        // One is ready to go, one is being taken, one waits for a frame.
        permissions::tests::heard(&[], &[SCREENSHOTS]);
        encoded(&second, &picture());
        assert!(next().is_none());
        refused(&requests(), &[1, 2, 3], Refusal::NotAllowed);
        clear();
        permissions::clear();
    }

    #[test]
    fn one_photo_at_a_time_goes_out_as_a_png_in_parts() {
        let _alone = alone(true);
        receive(&[order(1), order(2)]);
        let first = next().unwrap();
        assert!(next().is_none(), "one at a time");
        encoded(&first, &picture());
        let sent = requests();
        let ToServer::PhotoPart(part) = &sent[0] else {
            panic!("not a part: {sent:?}");
        };
        assert_eq!((part.id, part.width, part.height), (1, 64, 36));
        assert_eq!(next().unwrap().id, 2);
        failed(2, "the game draws in HDR");
        assert!(matches!(&requests()[..], [ToServer::PhotoFailed(f)] if f.id == 2));
        clear();
        permissions::clear();
    }
}
