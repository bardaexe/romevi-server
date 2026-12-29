// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Words as white ink of some opacity, with the system's font (GDI): drawn larger than they are shown and
//! averaged, so that letters keep their shape and their edges are smooth.

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

use super::paint::{PIXEL_BYTES, Picture};
use crate::pages::notice::bitmap_info;

/// Words are drawn this many times as large each way: more for small letters, which have few pixels.
const FINE: i32 = 4;
const COARSE: i32 = 2;
/// From this size on, in pixels, [`COARSE`] is enough.
const COARSE_FROM: f32 = 24.0;

/// Room beside the words, in pixels: a letter may lean out of its place.
const EDGE: i32 = 2;
const INK: COLORREF = COLORREF(0x00FF_FFFF);

/// Words to paint.
#[derive(Clone, Copy)]
pub(in crate::pages) struct Text<'a> {
    pub(in crate::pages) text: &'a str,
    /// The size of its letters, in the frame's pixels.
    pub(in crate::pages) letters: f32,
    /// The widest it may be.
    pub(in crate::pages) width: u32,
    pub(in crate::pages) weight: FONT_WEIGHT,
    /// It may take more than one line; else what does not fit is left out.
    pub(in crate::pages) lines: bool,
    /// It reads from right to left.
    pub(in crate::pages) rtl: bool,
}

impl Text<'_> {
    /// Its picture, as large as the words; none when the system cannot draw text.
    pub(in crate::pages) fn paint(&self) -> Option<Picture> {
        // The system reads an empty text's place in memory all the same, where there is none.
        if self.text.is_empty() {
            return Some(Picture::default());
        }
        let times = if self.letters >= COARSE_FROM {
            COARSE
        } else {
            FINE
        };
        let mut text: Vec<u16> = self.text.encode_utf16().collect();
        // SAFETY: plain GDI on objects made here and deleted before returning.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let font = self.font(times);
            let before = SelectObject(dc, font.into());
            let picture = ink(dc, &mut text, self.width as i32, times, self.format());
            SelectObject(dc, before);
            let _ = DeleteObject(font.into());
            let _ = DeleteDC(dc);
            picture
        }
    }

    fn format(&self) -> DRAW_TEXT_FORMAT {
        let mut format = DT_CENTER | DT_NOPREFIX;
        format |= if self.lines {
            DT_WORDBREAK
        } else {
            DT_SINGLELINE | DT_END_ELLIPSIS
        };
        if self.rtl {
            format |= DT_RTLREADING;
        }
        format
    }

    /// Its font, `times` as large, which the caller deletes.
    ///
    /// # Safety
    /// None of its own: it only calls the system.
    unsafe fn font(&self, times: i32) -> HFONT {
        // SAFETY: plain creation.
        unsafe {
            CreateFontW(
                -(self.letters * times as f32).round() as i32,
                0,
                0,
                0,
                self.weight.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                u32::from(DEFAULT_PITCH.0 | FF_SWISS.0),
                w!("Segoe UI"),
            )
        }
    }
}

/// The width and height of `text` within `width` pixels. Several lines are made about as long as each
/// other: as narrow as they can be without one more, so that no word stands alone on the last.
///
/// # Safety
/// `dc` is a live memory DC with a font selected.
unsafe fn measured(
    dc: HDC,
    text: &mut [u16],
    width: i32,
    times: i32,
    format: DRAW_TEXT_FORMAT,
) -> (i32, i32) {
    let mut within = |width: i32| {
        let mut area = RECT {
            right: width * times,
            ..RECT::default()
        };
        // SAFETY: the caller's promise; only measured.
        unsafe { DrawTextW(dc, text, &mut area, format | DT_CALCRECT) };
        let wide = area.right - area.left;
        (
            (wide + times - 1) / times,
            (area.bottom + times - 1) / times,
        )
    };
    // One line is measured as wide as it is, also where that is wider than its room.
    let (widest, tall) = within(width);
    let widest = widest.clamp(1, width);
    if !format.contains(DT_WORDBREAK) {
        return (widest, tall);
    }
    let (mut narrow, mut wide) = (0, widest);
    while wide - narrow > 1 {
        let between = narrow.midpoint(wide);
        let (needed, height) = within(between);
        // A word longer than the width sticks out of it.
        if height > tall || needed > between {
            narrow = between;
        } else {
            wide = between;
        }
    }
    (wide, tall)
}

/// `text` drawn with `dc`'s font within `width` pixels, `times` as large, and averaged to its size.
///
/// # Safety
/// `dc` is a live memory DC with a font selected.
unsafe fn ink(
    dc: HDC,
    text: &mut [u16],
    width: i32,
    times: i32,
    format: DRAW_TEXT_FORMAT,
) -> Option<Picture> {
    // SAFETY: the caller's promise; the bitmap is made and deleted here, its memory holds `columns` x
    // `rows` pixels of 32 bits and is read only after `GdiFlush`.
    unsafe {
        let (words, tall) = measured(dc, text, width, times, format);
        let wide = words + 2 * EDGE;
        if tall <= 0 {
            return None;
        }
        let info = bitmap_info(wide * times, tall * times);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let before = SelectObject(dc, bitmap.into());
        let (columns, rows) = ((wide * times) as usize, (tall * times) as usize);
        std::ptr::write_bytes(bits.cast::<u8>(), 0, columns * rows * PIXEL_BYTES);
        SetTextColor(dc, INK);
        SetBkMode(dc, TRANSPARENT);
        let mut area = RECT {
            left: EDGE * times,
            top: 0,
            right: (EDGE + words) * times,
            bottom: tall * times,
        };
        DrawTextW(dc, text, &mut area, format);
        let _ = GdiFlush();
        let drawn = std::slice::from_raw_parts(bits.cast::<[u8; PIXEL_BYTES]>(), columns * rows);
        let picture = averaged(drawn, columns, times as usize);
        SelectObject(dc, before);
        let _ = DeleteObject(bitmap.into());
        Some(picture)
    }
}

/// White ink on black, `columns` wide, as white of that opacity, `times` smaller each way.
fn averaged(drawn: &[[u8; PIXEL_BYTES]], columns: usize, times: usize) -> Picture {
    let (width, height) = (columns / times, drawn.len() / columns / times);
    let mut sums = vec![0u32; width * height];
    for (row, line) in drawn.chunks_exact(columns).enumerate() {
        let to = &mut sums[row / times * width..][..width];
        for (sum, inked) in to.iter_mut().zip(line.chunks_exact(times)) {
            *sum += inked.iter().map(|pixel| u32::from(pixel[1])).sum::<u32>();
        }
    }
    let whole = (times * times) as u32;
    let share = |sum: &u32| [((sum + whole / 2) / whole) as u8; PIXEL_BYTES];
    Picture {
        width,
        height,
        pixels: sums.iter().flat_map(share).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Text<'_> {
        Text {
            text,
            letters: 14.0,
            width: 200,
            weight: FW_NORMAL,
            lines: false,
            rtl: false,
        }
    }

    #[test]
    fn long_words_take_more_lines_or_are_cut_off() {
        let long = "Words that are much longer than the room there is for them here";
        let one = text(long).paint().expect("text");
        let all = Text {
            lines: true,
            ..text(long)
        };
        let all = all.paint().expect("text");
        assert!(all.height >= 2 * one.height);
        // No line is much shorter than the others: there is ink near both sides of the last.
        let last = &all.pixels[all.width * (all.height - one.height) * 4..];
        let inked = |column: usize| last.chunks_exact(all.width * 4).any(|r| r[column * 4] > 60);
        let first = (0..all.width).find(|column| inked(*column)).expect("ink");
        assert!(first < all.width / 4, "{first} of {}", all.width);
        for picture in [one, all] {
            assert!(picture.width <= 200 + 2 * EDGE as usize);
            assert_eq!(picture.pixels.len(), picture.width * picture.height * 4);
        }
        assert_eq!(text("").paint().expect("nothing").width, 0);
    }

    #[test]
    fn ink_is_averaged() {
        let (black, white) = ([0; 4], [255; 4]);
        let picture = averaged(
            &[black, white, white, white, black, black, white, white],
            4,
            2,
        );
        assert_eq!((picture.width, picture.height), (2, 1));
        assert_eq!(picture.pixels, [[64; 4], [255; 4]].concat());
    }
}
