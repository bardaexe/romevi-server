// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Photos of this game's frame for the server (`romevi_session::photo`, `player:TakePhoto`).
//!
//! The server orders a photo (`photo`); the game takes it only once the player allowed
//! screenshots for this server on their own PC (`crate::pages::capture`: kept by the launcher,
//! or asked now on the framework's prompt), and refuses it otherwise, whatever the server says.
//! The order waits here ([`receive`]); the pages' drawing (`crate::pages::compose`) takes the next
//! frame as the game drew it, before anything of the server's or the framework's is drawn on
//! it, and hands the pixels back once the copy has run ([`captured`]). They are made RGBA and
//! scaled down to the width asked for ([`scaled`]), encoded as PNG off the game's threads, and
//! sent in parts ([`requests`], a few each time the session sends) once the sign over the game
//! said the screenshot was taken (`crate::pages::capture::sign`). One photo at a time; the next
//! order waits for it. Every photo taken is written in `framework.log`.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::capture::Kind;
use romevi_session::packet::ToServer;
use romevi_session::photo::{self, Ask, Failed, MAX_WHY};

use crate::pages::capture::{self, consent::Decision, sign};

/// The most orders kept waiting; past it, the newest is refused.
const MOST_WAITING: usize = 16;
/// The longest a photo's parts wait for its notice to be drawn; past it, the photo is not sent.
const NOTICE_WAIT: Duration = Duration::from_secs(5);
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

/// A photo taken and encoded, held until its notice was drawn.
struct Held {
    id: u64,
    parts: Vec<photo::Part>,
    /// When the notice was set.
    noticed: Instant,
}

#[derive(Default)]
struct State {
    /// Orders waiting for the player's answer.
    asking: Vec<Ask>,
    /// Orders allowed, not yet taken.
    waiting: VecDeque<Ask>,
    /// The photo being taken or encoded.
    taking: Option<Ask>,
    /// Photos encoded, waiting for their notice.
    held: VecDeque<Held>,
    /// What goes to the server, oldest first.
    outbox: VecDeque<ToServer>,
}

static STATE: Mutex<State> = Mutex::new(State {
    asking: Vec::new(),
    waiting: VecDeque::new(),
    taking: None,
    held: VecDeque::new(),
    outbox: VecDeque::new(),
});

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    work(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The server's photo orders, from the session's thread: each asks the player's consent first.
pub(crate) fn receive(orders: &[Order]) {
    for order in orders {
        if let Order::Photo(ask) = order {
            if !ask.fits() {
                with(|state| fail(state, ask.id, "the order's words are too long"));
                continue;
            }
            let decision = capture::want(Kind::Screenshots, ask.id, &ask.resource, &ask.reason);
            with(|state| match decision {
                Decision::Allowed(_) => allow(state, ask.clone()),
                Decision::Refused(why) => fail(state, ask.id, why),
                Decision::Waiting => state.asking.push(ask.clone()),
            });
        }
    }
}

/// `ask` may be taken: it waits for the frame.
fn allow(state: &mut State, ask: Ask) {
    if state.waiting.len() < MOST_WAITING {
        state.waiting.push_back(ask);
    } else {
        fail(state, ask.id, "too many photos were asked for at once");
    }
}

/// The player's answers for the orders that waited for them.
fn answered() {
    let decided = capture::decided(Kind::Screenshots);
    if decided.is_empty() {
        return;
    }
    with(|state| {
        for (want, decision) in decided {
            let Some(at) = state.asking.iter().position(|ask| ask.id == want.id) else {
                continue;
            };
            let ask = state.asking.swap_remove(at);
            match decision {
                Decision::Allowed(_) => allow(state, ask),
                Decision::Refused(why) => fail(state, ask.id, why),
                Decision::Waiting => state.asking.push(ask),
            }
        }
    });
}

fn fail(state: &mut State, id: u64, why: &str) {
    state.outbox.push_back(ToServer::PhotoFailed(Failed {
        id,
        why: why.chars().take(MAX_WHY).collect(),
    }));
}

/// For the pages' drawing, at a present: the photo to take now, if one waits and none is under
/// way. It is under way until [`captured`] or [`failed`].
pub(crate) fn next() -> Option<Ask> {
    with(|state| {
        if state.taking.is_some() {
            return None;
        }
        state.taking = state.waiting.pop_front();
        state.taking.clone()
    })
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
            let noticed = Instant::now();
            sign::noticed(sign::screenshot_words(&capture::server_name()), noticed);
            with(|state| {
                state.held.push_back(Held {
                    id: ask.id,
                    parts,
                    noticed,
                });
                state.taking = None;
            });
        }
        Err(why) => failed(ask.id, why),
    }
}

/// The photos whose notice was drawn go out; one whose notice was not drawn in [`NOTICE_WAIT`]
/// by `now` is not sent.
fn release(state: &mut State, now: Instant) {
    while let Some(held) = state.held.front() {
        if sign::drawn_since(held.noticed) {
            let Some(held) = state.held.pop_front() else {
                break;
            };
            let parts = held.parts.into_iter().map(ToServer::PhotoPart);
            state.outbox.extend(parts);
        } else if now.saturating_duration_since(held.noticed) >= NOTICE_WAIT {
            let id = held.id;
            state.held.pop_front();
            tracing::info!("photo: the server's photo {id} was not sent: its notice did not show");
            fail(state, id, "the notice could not be shown");
        } else {
            break;
        }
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
    answered();
    with(|state| {
        release(state, Instant::now());
        let count = state.outbox.len().min(PARTS_PER_SEND);
        state.outbox.drain(..count).collect()
    })
}

/// The session ended: what was asked of this game is forgotten.
pub(crate) fn clear() {
    with(|state| *state = State::default());
}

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

    fn ask(id: u64) -> Ask {
        Ask {
            id,
            width: 64,
            resource: "gallery".into(),
            reason: String::new(),
        }
    }

    /// Holds the captures' state for one test, the screenshots allowed or never asked.
    fn alone(allowed: bool) -> std::sync::MutexGuard<'static, ()> {
        let alone = capture::prompt::tests::ALONE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let kinds = [Kind::Screenshots];
        let (allowed, never) = if allowed {
            (&kinds[..], &[][..])
        } else {
            (&[][..], &kinds[..])
        };
        capture::prompt::tests::heard(allowed, never);
        sign::clear();
        clear();
        alone
    }

    #[test]
    fn one_photo_at_a_time_goes_out_as_a_png_in_parts_once_its_notice_was_drawn() {
        let _alone = alone(true);
        receive(&[Order::Photo(ask(1)), Order::Photo(ask(2))]);
        let first = next().unwrap();
        assert!(next().is_none(), "one at a time");
        encoded(&first, &frame(Layout::Rgba8, [5, 5, 5, 0], 128, 72));
        assert!(requests().is_empty(), "held until the notice was drawn");
        assert!(sign::current(Instant::now()).is_some());
        sign::drawn(Instant::now());
        let sent = requests();
        let ToServer::PhotoPart(part) = &sent[0] else {
            panic!("not a part: {sent:?}");
        };
        assert_eq!((part.id, part.width, part.height), (1, 64, 36));
        assert_eq!(next().unwrap().id, 2);
        failed(2, "the game draws in HDR");
        assert!(matches!(&requests()[..], [ToServer::PhotoFailed(f)] if f.id == 2));
        clear();
        capture::clear();
    }

    #[test]
    fn a_photo_the_player_did_not_allow_is_refused_without_a_frame() {
        let _alone = alone(false);
        receive(&[Order::Photo(ask(5))]);
        assert!(next().is_none(), "no frame is taken");
        let sent = requests();
        assert!(
            matches!(&sent[..], [ToServer::PhotoFailed(f)]
                if f.id == 5 && f.why == romevi_session::capture::NOT_ALLOWED),
            "{sent:?}"
        );
        clear();
        capture::clear();
    }

    #[test]
    fn a_photo_whose_notice_never_shows_is_not_sent() {
        let _alone = alone(true);
        receive(&[Order::Photo(ask(7))]);
        let taken = next().unwrap();
        encoded(&taken, &frame(Layout::Rgba8, [5, 5, 5, 0], 128, 72));
        with(|state| release(state, Instant::now() + NOTICE_WAIT));
        let sent = requests();
        assert!(
            matches!(&sent[..], [ToServer::PhotoFailed(f)] if f.id == 7),
            "{sent:?}"
        );
        clear();
        capture::clear();
    }
}
