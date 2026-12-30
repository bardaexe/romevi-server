// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own notice over the game: a dimmed panel with two lines of text, drawn into the
//! frame by `crate::pages::compose` without the pages' host, so it shows when no server page exists
//! and when the host is down. It is the server's hold while the player connects (a resource checking
//! them or queueing them: its words and bar), which alone is drawn over the join's loading screen too.
//! For a moment it also says why nothing was saved, after the player chose to save in the game's pause
//! menu. What the player answers (a lost connection, a kick) is a card's (`crate::pages::card`).
//!
//! The text is drawn on the CPU with the system's UI font (GDI, grayscale antialiasing) into a
//! picture of the panel's size, premultiplied BGRA like the pages' picture. It is drawn again
//! only when its words or the frame's size change.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

use crate::platform::join::Cover;

/// The panel's background is this opaque.
const DIM: f32 = 0.72;

/// The panel is this share of the frame's height tall, at least [`MIN_PANEL_HEIGHT`] pixels,
/// and [`PANEL_ASPECT`] times as wide as tall.
const PANEL_SHARE: u32 = 6;
const MIN_PANEL_HEIGHT: u32 = 96;
const PANEL_ASPECT: u32 = 5;

/// The picture's pixels: 32 bits, BGRX.
const PIXEL_BITS: u16 = 32;
const PIXEL_BYTES: usize = 4;

/// The text's colour (`0x00BBGGRR`): white.
const WHITE: u32 = 0x00FF_FFFF;

/// The two lines: the top and bottom of each, and its letters' height, as shares of the
/// panel's height, with the font's weight.
const LINES: [(f32, f32, f32, FONT_WEIGHT); 2] = [
    (0.10, 0.56, 0.27, FW_SEMIBOLD),
    (0.56, 0.90, 0.20, FW_NORMAL),
];

/// The same on the cover, which is the whole frame.
const COVER_LINES: [(f32, f32, f32, FONT_WEIGHT); 2] = [
    (0.42, 0.50, 0.042, FW_SEMIBOLD),
    (0.51, 0.57, 0.026, FW_NORMAL),
];
/// A letter is about this share of its height wide, and a line may fill this share of the picture:
/// longer words get smaller letters.
const LETTER_WIDTH: f32 = 0.55;
const LINE_WIDTH: f32 = 0.92;

/// The smallest letters drawn, in pixels.
const MIN_LETTER_HEIGHT: i32 = 8;

/// A byte's largest value, as a share's whole.
const FULL: f32 = 255.0;

/// Where the panel goes on a frame, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Panel {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The panel on a `width` x `height` frame: centred, a sixth of its height tall (at least
/// 96 pixels, as the frame allows) and five times as wide as tall, within the frame.
pub(crate) fn panel(width: u32, height: u32) -> Panel {
    let tall = (height / PANEL_SHARE).max(MIN_PANEL_HEIGHT).min(height);
    let wide = tall.saturating_mul(PANEL_ASPECT).min(width);
    Panel {
        x: (width - wide) / 2,
        y: (height - tall) / 2,
        width: wide,
        height: tall,
    }
}

/// The panel's picture, `width` x `height`, with `lines` centred on it (the first larger), white
/// on `ground`. None when the system cannot draw text.
fn paint_with(
    lines: &[String; 2],
    bands: [(f32, f32, f32, FONT_WEIGHT); 2],
    (width, height): (u32, u32),
    ground: Ground,
) -> Option<Vec<u8>> {
    let lines: Vec<Line> = lines
        .iter()
        .zip(bands)
        .map(|(text, (top, bottom, size, weight))| Line {
            text,
            top,
            bottom,
            size: fitting(text, size, width, height),
            weight,
        })
        .collect();
    paint_lines(&lines, width, height, ground)
}

/// The letters' height for `text` on a `width` x `height` picture: `size`, or as much as lets the
/// whole line fit.
fn fitting(text: &str, size: f32, width: u32, height: u32) -> f32 {
    let letters = text.chars().count().max(1) as f32;
    let most = width as f32 * LINE_WIDTH / (letters * LETTER_WIDTH * height.max(1) as f32);
    size.min(most)
}

/// A line of text on a picture: its band (the top and bottom, as shares of the picture's
/// height), its letters' height as a share of it, and the font's weight.
pub(crate) struct Line<'a> {
    pub text: &'a str,
    pub top: f32,
    pub bottom: f32,
    pub size: f32,
    pub weight: FONT_WEIGHT,
}

/// A picture, `width` x `height`, with `lines` centred in their bands, white on `ground`,
/// premultiplied BGRA. None when the system cannot draw text.
pub(crate) fn paint_lines(
    lines: &[Line],
    width: u32,
    height: u32,
    ground: Ground,
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let (w, h) = (i32::try_from(width).ok()?, i32::try_from(height).ok()?);
    let info = bitmap_info(w, h);
    let length = width as usize * height as usize * PIXEL_BYTES;
    // SAFETY: plain GDI on objects made here and deleted before returning; the DIB's bits hold
    // `length` bytes (32-bit rows need no padding) and are read only after `GdiFlush`.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            return None;
        };
        let before = SelectObject(dc, bitmap.into());
        std::ptr::write_bytes(bits.cast::<u8>(), 0, length);
        SetTextColor(dc, COLORREF(WHITE));
        SetBkMode(dc, TRANSPARENT);
        // The system reads an empty text's place in memory all the same, where there is none.
        for line in lines.iter().filter(|line| !line.text.is_empty()) {
            draw_line(dc, line, width, height);
        }
        let _ = GdiFlush();
        let drawn = std::slice::from_raw_parts(bits.cast::<u8>(), length);
        let pixels = compose(drawn, width as usize, ground);
        SelectObject(dc, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        Some(pixels)
    }
}

/// Draw `line` on `dc`'s picture of `width` x `height`.
///
/// # Safety
/// `dc` is a live memory DC with a bitmap of that size selected.
unsafe fn draw_line(dc: HDC, line: &Line, width: u32, height: u32) {
    // SAFETY: the caller's promise; the font is made and deleted here.
    unsafe {
        let font = CreateFontW(
            -((height as f32 * line.size).round() as i32).max(MIN_LETTER_HEIGHT),
            0,
            0,
            0,
            line.weight.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            u32::from(DEFAULT_PITCH.0 | FF_SWISS.0),
            w!("Segoe UI"),
        );
        let previous = SelectObject(dc, font.into());
        let mut text: Vec<u16> = line.text.encode_utf16().collect();
        let mut area = RECT {
            left: 0,
            top: (height as f32 * line.top) as i32,
            right: width as i32,
            bottom: (height as f32 * line.bottom) as i32,
        };
        DrawTextW(
            dc,
            &mut text,
            &mut area,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(dc, previous);
        let _ = DeleteObject(font.into());
    }
}

/// The picture's bitmap: `w` x `h`, top-down rows of 32-bit pixels.
pub(crate) fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Top-down rows.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: PIXEL_BITS,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// What the text is on.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Ground {
    /// The colour of the player's own overlay, this opaque, with round corners.
    Panel(f32),
    /// The plain cover: the sky at dusk over the whole picture, from its top to its bottom.
    Dusk,
}

/// The overlay's page (`crate::pages::opening`), as blue, green and red.
const PAGE: [f32; 3] = [16.0, 9.0, 11.0];
/// The plain cover's colours at the top and at the bottom, as blue, green and red.
const DUSK: [[f32; 3]; 2] = [[43.0, 16.0, 23.0], [99.0, 47.0, 138.0]];
/// A panel's corners are round by this share of its height.
const ROUND: f32 = 0.18;

impl Ground {
    /// Its colour and how opaque it is at `x`, `y` of a picture `width` x `height`.
    fn at(self, (x, y): (usize, usize), (width, height): (usize, usize)) -> ([f32; 3], f32) {
        match self {
            Ground::Panel(dim) => (PAGE, dim * within(x, y, width, height)),
            Ground::Dusk => {
                let down = y as f32 / height.max(1) as f32;
                let [top, bottom] = DUSK;
                let colour = [0, 1, 2].map(|part| top[part] + (bottom[part] - top[part]) * down);
                (colour, 1.0)
            }
        }
    }
}

/// How much of the pixel `x`, `y` lies within a panel `width` x `height` with round corners.
fn within(x: usize, y: usize, width: usize, height: usize) -> f32 {
    let radius = height as f32 * ROUND;
    let past = |at: usize, size: usize| {
        let middle = size as f32 / 2.0;
        ((at as f32 + 0.5 - middle).abs() - middle + radius).max(0.0)
    };
    let outside = past(x, width).hypot(past(y, height)) - radius;
    (0.5 - outside).clamp(0.0, 1.0)
}

/// White text whose coverage GDI drew (gray on black, BGRX, rows of `width`) on `ground`, as
/// premultiplied BGRA.
fn compose(drawn: &[u8], width: usize, ground: Ground) -> Vec<u8> {
    let texels = drawn.as_chunks::<PIXEL_BYTES>().0;
    let size = (width, texels.len() / width.max(1));
    let mut pixels = Vec::with_capacity(drawn.len());
    for (index, texel) in texels.iter().enumerate() {
        let cover = texel[0].max(texel[1]).max(texel[2]);
        let alpha = f32::from(cover) / FULL;
        let (colour, dim) = ground.at((index % width, index / width), size);
        let behind = dim * (1.0 - alpha);
        let mixed = colour.map(|part| (f32::from(cover) + part * behind).round() as u8);
        let opaque = ((alpha + behind) * FULL).round() as u8;
        pixels.extend_from_slice(&[mixed[0], mixed[1], mixed[2], opaque]);
    }
    pixels
}

/// What the notice says while a server's resource holds the join, when it says nothing itself.
pub(crate) const CONNECTING: &str = "Connecting to the server\u{2026}";

/// The words of the hold's notice: the resource's message (or [`CONNECTING`]), then its bar
/// in percent (nothing without a bar).
pub(crate) fn hold_lines(message: &str, percent: Option<u8>) -> [String; 2] {
    let first = if message.is_empty() {
        CONNECTING.to_owned()
    } else {
        message.to_owned()
    };
    [
        first,
        percent.map_or(String::new(), |percent| format!("{percent}%")),
    ]
}

/// The server's hold while the player connects: its message and bar, while it lasts.
static HOLD: Mutex<Option<(String, Option<u8>)>> = Mutex::new(None);

/// A resource of the server holds the join: show its words (and its bar, in percent).
pub(crate) fn show_hold(message: &str, percent: Option<u8>) {
    *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some((message.to_owned(), percent));
}

/// The hold is over (in, or refused): its notice goes.
pub(crate) fn hide_hold() {
    *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The words of the server's hold, while there is one.
pub(crate) fn held() -> Option<[String; 2]> {
    let hold = HOLD.lock().unwrap_or_else(|e| e.into_inner());
    let (message, percent) = hold.as_ref()?;
    Some(hold_lines(message, *percent))
}

/// Whether a server's hold is shown.
pub(crate) fn holding() -> bool {
    HOLD.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// How long the notice says that nothing was saved.
const NOT_SAVED_FOR: Duration = Duration::from_secs(4);

/// The words after a save was refused in the pause menu at `refused`, while they show at `now`.
fn not_saved(refused: Option<Instant>, now: Instant) -> Option<[String; 2]> {
    (now.saturating_duration_since(refused?) < NOT_SAVED_FOR).then(|| {
        [
            "You can't save the game on a server".to_owned(),
            "Your single player saves stay as they are".to_owned(),
        ]
    })
}

/// What a join, a switch or a leave says of itself, while it is under way.
static WORDS: Mutex<Option<[String; 2]>> = Mutex::new(None);

/// Say `lines` over the cover of a join, a switch or a leave.
pub(crate) fn cover(lines: [String; 2]) {
    *WORDS.lock().unwrap_or_else(|e| e.into_inner()) = Some(lines);
}

/// The way is over: its words go.
pub(crate) fn uncover() {
    *WORDS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The cover's words and their place, while there are any: those of a resource of the next server while
/// it holds the join, or the line one of this server set over the loading screen.
fn covered() -> Option<Shown> {
    let place = match crate::platform::join::cover() {
        Cover::Line => Place::Line,
        Cover::Plain => Place::Whole,
        Cover::Gone => return None,
    };
    // Under the loading screen of a game that starts on a server a hold has its panel.
    if crate::platform::join::loading() && holding() {
        return None;
    }
    if let Some(line) = crate::platform::sky::line() {
        // The framework's own words come before a resource's line.
        let warned = held();
        return Some(Shown {
            lines: warned.unwrap_or([line, String::new()]),
            place,
        });
    }
    let words = WORDS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // The plain cover stands in for a resource's loading screen too, which may say nothing.
    let bare = place == Place::Whole && crate::platform::join::kept();
    let lines = words.or_else(|| bare.then(Default::default))?;
    Some(Shown {
        lines: held().unwrap_or(lines),
        place,
    })
}

/// Where the framework's notice goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Over the whole frame (the plain cover).
    Whole,
    /// One small line at the bottom, over the game's own loading screen.
    Line,
    /// A panel in the middle.
    Middle,
    /// A strip in the top right corner, with one line: the player's own overlay's.
    Corner,
}

impl Place {
    /// Whether nothing else of the framework's is shown beside it.
    pub(crate) fn is_alone(self) -> bool {
        matches!(self, Place::Whole | Place::Line)
    }
}

/// What the framework shows as its notice now: its words and its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub lines: [String; 2],
    pub place: Place,
}

/// The cover while it is up, else the notice at `now`, else the player's own overlay's.
pub(crate) fn shown(now: Instant) -> Option<Shown> {
    // A card in the middle says all there is to say there, a hold's words too.
    let free = !super::card::has_the_middle();
    covered()
        .or_else(|| {
            notice(now).filter(|_| free).map(|lines| Shown {
                lines,
                place: Place::Middle,
            })
        })
        .or_else(|| {
            super::social::notice(now).map(|lines| Shown {
                lines,
                place: Place::Corner,
            })
        })
}

/// Where `shown` goes on a `width` x `height` frame.
pub(crate) fn place(shown: &Shown, width: u32, height: u32) -> Panel {
    match shown.place {
        Place::Whole => Panel {
            x: 0,
            y: 0,
            width,
            height,
        },
        Place::Line => bottom_line(width, height),
        Place::Middle => panel(width, height),
        Place::Corner => corner(width, height),
    }
}

/// The corner's strip is this share of the frame's height tall, at least [`MIN_STRIP_HEIGHT`]
/// pixels, [`STRIP_ASPECT`] times as wide as tall, and half its height from the frame's edges.
const STRIP_SHARE: u32 = 24;
const MIN_STRIP_HEIGHT: u32 = 28;
const STRIP_ASPECT: u32 = 10;
/// Its one line: over all of it, its letters this share of its height.
const STRIP_LETTERS: f32 = 0.42;

/// The strip in the top right corner of a `width` x `height` frame, within it.
fn corner(width: u32, height: u32) -> Panel {
    let tall = (height / STRIP_SHARE).max(MIN_STRIP_HEIGHT).min(height);
    let wide = tall.saturating_mul(STRIP_ASPECT).min(width);
    let margin = (tall / 2).min(width - wide).min(height - tall);
    Panel {
        x: width - wide - margin,
        y: margin,
        width: wide,
        height: tall,
    }
}

/// The line at the bottom takes this share of the frame's width, and stands this many of its own heights
/// over the frame's edge; it is as tall as the corner's strip, and its background this opaque.
const LINE_SHARE: f32 = 0.6;
const LINE_DIM: f32 = 0.45;

fn bottom_line(width: u32, height: u32) -> Panel {
    let tall = (height / STRIP_SHARE).max(MIN_STRIP_HEIGHT).min(height);
    let wide = ((width as f32 * LINE_SHARE) as u32).min(width);
    Panel {
        x: (width - wide) / 2,
        y: height - tall - tall.min(height - tall),
        width: wide,
        height: tall,
    }
}

/// The two lines as one.
fn as_one(lines: &[String; 2]) -> String {
    let said: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|line| !line.is_empty())
        .collect();
    said.join("  \u{b7}  ")
}

/// `text` alone on a strip, its letters as large as the strip and the text allow.
fn strip(text: &str, (width, height): (u32, u32), dim: f32) -> Option<Vec<u8>> {
    let line = Line {
        text,
        top: 0.0,
        bottom: 1.0,
        size: fitting(text, STRIP_LETTERS, width, height),
        weight: FW_SEMIBOLD,
    };
    paint_lines(&[line], width, height, Ground::Panel(dim))
}

/// `shown`'s picture, `width` x `height`: the plain cover opaque, the rest see-through.
pub(crate) fn paint_shown(shown: &Shown, width: u32, height: u32) -> Option<Vec<u8>> {
    match shown.place {
        Place::Whole => paint_with(&shown.lines, COVER_LINES, (width, height), Ground::Dusk),
        Place::Middle => paint_with(&shown.lines, LINES, (width, height), Ground::Panel(DIM)),
        Place::Line => strip(&as_one(&shown.lines), (width, height), LINE_DIM),
        Place::Corner => strip(&shown.lines[0], (width, height), DIM),
    }
}

/// The notice's words at `now`: the server's hold while there is one, else why nothing was saved
/// ([`not_saved`]), else what of ROME VI is off in this game.
pub(crate) fn notice(now: Instant) -> Option<[String; 2]> {
    held()
        .or_else(|| not_saved(romevi_game::saves::refused_in_menu(), now))
        .or_else(|| crate::platform::parts_off::words(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_is_centred_and_stays_within_the_frame() {
        assert_eq!(
            panel(1920, 1080),
            Panel {
                x: 510,
                y: 450,
                width: 900,
                height: 180
            }
        );
        // A small or narrow frame: as much as fits.
        let small = panel(300, 80);
        assert_eq!((small.width, small.height), (300, 80));
        assert_eq!((small.x, small.y), (0, 0));
        let narrow = panel(400, 2000);
        assert!(narrow.x + narrow.width <= 400 && narrow.y + narrow.height <= 2000);
    }

    #[test]
    fn a_long_reason_gets_smaller_letters_and_a_short_one_keeps_its_size() {
        let size = COVER_LINES[0].2;
        assert_eq!(fitting("Joining Vice", size, 1920, 1080), size);
        let reason = "The server refused to let you in: ".repeat(4);
        let small = fitting(&reason, size, 1920, 1080);
        assert!(small < size);
        let wide = reason.chars().count() as f32 * LETTER_WIDTH * small * 1080.0;
        assert!(wide <= 1920.0 * LINE_WIDTH + 1.0);
    }

    #[test]
    fn the_corner_s_strip_stays_within_the_frame_and_has_one_line() {
        let strip = corner(1920, 1080);
        assert_eq!((strip.width, strip.height), (450, 45));
        assert_eq!((strip.x, strip.y), (1920 - 450 - 22, 22));
        for (width, height) in [(200, 20), (100, 2000), (1, 1)] {
            let strip = corner(width, height);
            assert!(strip.x + strip.width <= width && strip.y + strip.height <= height);
        }
        let shown = Shown {
            lines: ["2 new messages - Home".to_owned(), String::new()],
            place: Place::Corner,
        };
        let pixels = paint_shown(&shown, strip.width, strip.height).expect("text");
        assert!(pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[1] > 200));
    }

    #[test]
    fn the_line_under_the_loading_screen_is_small_and_low_and_says_both() {
        let line = bottom_line(1920, 1080);
        assert_eq!((line.width, line.height), (1152, 45));
        assert!(line.y > 900 && line.y + line.height < 1080);
        for (width, height) in [(200, 20), (100, 2000), (1, 1)] {
            let line = bottom_line(width, height);
            assert!(line.x + line.width <= width && line.y + line.height <= height);
        }
        let lines = ["Joining Vice".to_owned(), "Leaving the server".to_owned()];
        assert_eq!(as_one(&lines), "Joining Vice  \u{b7}  Leaving the server");
        assert_eq!(as_one(&hold_lines("Queue", None)), "Queue");
    }

    #[test]
    fn a_hold_shows_its_words_and_bar() {
        assert_eq!(
            hold_lines("Position 3 of 12", Some(25)),
            ["Position 3 of 12".to_owned(), "25%".to_owned()]
        );
        assert_eq!(hold_lines("", None), [CONNECTING.to_owned(), String::new()]);
        // The hold is what shows, whatever else there is to say.
        show_hold("Waiting for a slot", None);
        assert!(holding());
        assert_eq!(
            notice(Instant::now()),
            Some(["Waiting for a slot".to_owned(), String::new()])
        );
        hide_hold();
        assert!(!holding());
    }

    /// A hold without a bar, and the cover's one line: drawing the empty second line ended the
    /// game.
    #[test]
    fn a_notice_with_one_line_is_drawn() {
        let lines = hold_lines("Waiting for a slot", None);
        let pixels = paint_with(&lines, LINES, (900, 180), Ground::Panel(DIM))
            .expect("the system draws text");
        assert!(pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[1] > 200));
    }

    #[test]
    fn the_plain_cover_hides_all_of_the_world_and_is_not_black() {
        let lines = ["Joining Vice".to_owned(), String::new()];
        let shown = Shown {
            lines,
            place: Place::Whole,
        };
        let pixels = paint_shown(&shown, 640, 360).expect("text");
        let pixels = pixels.as_chunks::<4>().0;
        assert!(pixels.iter().all(|pixel| pixel[3] == 255));
        let bottom = pixels[pixels.len() - 1];
        assert!(bottom[2] > 100, "dusk at the horizon: {bottom:?}");
        assert!(pixels[0] != bottom);
    }

    #[test]
    fn a_refused_save_is_explained_for_a_moment() {
        let refused = Instant::now();
        assert_eq!(not_saved(None, refused), None);
        assert!(not_saved(Some(refused), refused).is_some());
        assert_eq!(not_saved(Some(refused), refused + NOT_SAVED_FOR), None);
    }

    #[test]
    fn the_text_is_white_over_a_dimmed_panel() {
        let lines = hold_lines("Position 3 of 12", Some(25));
        let (width, height) = (900, 180);
        let pixels = paint_with(&lines, LINES, (width, height), Ground::Panel(DIM))
            .expect("the system draws text");
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        // Its corners are round; its edge is the background alone, partly see-through.
        assert_eq!(&pixels[..4], &[0; 4]);
        let dim = (DIM * 255.0).round() as u8;
        let edge = (width / 2 * 4) as usize;
        assert_eq!(pixels[edge + 3], dim);
        assert!(pixels[edge..edge + 3].iter().all(|part| *part < 20));
        // Some text is drawn, fully white where it covers, in both lines' bands.
        let row = |y: u32| &pixels[(y * width * 4) as usize..((y + 1) * width * 4) as usize];
        let white = |rows: std::ops::Range<u32>| {
            rows.flat_map(|y| {
                row(y)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| p[1])
                    .collect::<Vec<_>>()
            })
            .filter(|&g| g > 200)
            .count()
        };
        assert!(white(18..100) > 100, "the first line");
        assert!(white(100..162) > 50, "the second line");
        // Premultiplied: no colour above its alpha.
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0] <= p[3] && p[1] <= p[3])
        );
    }
}
