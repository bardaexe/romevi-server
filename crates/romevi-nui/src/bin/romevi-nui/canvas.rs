// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A picture the engine draws and the game is handed: a web view, the rendering context it draws
//! into and the memory it is handed over in. The screen's pages have one ([`Host`]), and so has
//! every page drawn into the world ([`super::views`]).

use servo::{DeviceIntRect, WebView};
use std::time::Instant;

use super::*;

pub(super) struct Canvas {
    pub(super) webview: WebView,
    pub(super) context: Rc<dyn RenderingContext>,
    /// The memory the picture is handed over in.
    pub(super) picture: Shared,
    /// The picture as the engine's own way reads it, converted for the game.
    pub(super) pixels: Vec<u8>,
    /// How the picture is read ([`Canvas::read_direct`]); `None` until the engine's graphics
    /// were asked what they can do.
    pub(super) direct: Option<Read>,
}

impl Canvas {
    /// A canvas of `webview`, drawn into `context`, handed over in `picture`.
    pub(super) fn new(
        webview: WebView,
        context: Rc<dyn RenderingContext>,
        picture: Shared,
    ) -> Self {
        Self {
            webview,
            context,
            picture,
            pixels: Vec::new(),
            direct: None,
        }
    }

    /// Paint the engine's new picture and hand it to the game; what it took goes in `stats`,
    /// what went wrong in `delegate`'s notes.
    pub(super) fn publish(&mut self, delegate: &Delegate, stats: Option<&mut Stats>) {
        let started = Instant::now();
        // Each canvas has its own context: the one painted is the one current.
        if let Err(error) = self.context.make_current() {
            delegate.note(format!("a picture could not be drawn: {error:?}"));
            return;
        }
        phase(Phase::Paint);
        self.webview.paint();
        let painted = Instant::now();
        phase(Phase::Read);
        if let Some((drawn, written)) = self.read_direct(delegate) {
            if let Some(stats) = stats {
                stats.pictures += 1;
                stats.paint += painted - started;
                stats.read += drawn - painted;
                stats.write += written - drawn;
                stats.pictured(written);
            }
            return;
        }
        let size = self.context.size2d().to_i32();
        let Some(image) = self.context.read_to_image(DeviceIntRect::from_size(size)) else {
            return;
        };
        let read = Instant::now();
        let (width, height) = (image.width(), image.height());
        // The engine's picture is RGBA, premultiplied; the game wants BGRA.
        self.pixels.clear();
        self.pixels.extend_from_slice(image.as_raw());
        let mut visible = false;
        for pixel in self.pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            visible |= pixel[3] != 0;
        }
        let converted = Instant::now();
        self.picture.write(width, height, visible, &self.pixels);
        if let Some(stats) = stats {
            stats.pictures += 1;
            stats.paint += painted - started;
            stats.read += read - painted;
            stats.convert += converted - read;
            stats.write += converted.elapsed();
            stats.pictured(Instant::now());
        }
    }

    /// Read the picture as the game wants it (BGRA, top row first) with as few copies as the
    /// engine's graphics allow, where the engine's own way makes three (its picture, upside
    /// down and RGBA, turned over, then made BGRA here and copied). Desktop OpenGL reads BGRA
    /// and the rows are turned over as they are handed over; ANGLE (OpenGL ES) reads BGRA with
    /// one extension, and straight into the shared memory, top row first, with another. `None`
    /// when it cannot (then the engine's way does), and otherwise when the engine finished
    /// drawing and when the picture was handed over.
    pub(super) fn read_direct(&mut self, delegate: &Delegate) -> Option<(Instant, Instant)> {
        use gleam::gl;
        /// `GL_ANGLE_pack_reverse_row_order`: rows read top to bottom.
        const PACK_REVERSE_ROW_ORDER_ANGLE: gl::GLenum = 0x93A4;
        let gl = self.context.gleam_gl_api();
        let way = self.way(&*gl, delegate);
        if way == Read::Engine {
            return None;
        }
        let size = self.context.size2d();
        let (width, height) = (size.width, size.height);
        // What the engine's own drawing left in the error flag is not ours.
        clear_errors(&*gl);
        self.context.prepare_for_rendering();
        // As the engine does before reading (a driver's bug it works around).
        gl.bind_vertex_array(0);
        gl.pixel_store_i(gl::PACK_ROW_LENGTH, 0);
        let read = |into: &mut [u8]| {
            gl.read_pixels_into_buffer(
                0,
                0,
                width as i32,
                height as i32,
                gl::BGRA,
                gl::UNSIGNED_BYTE,
                into,
            );
            gl.get_error() == gl::NO_ERROR
        };
        let (drawn, written) = if way == Read::Straight {
            // The drawing done first, so the shared picture is only being written while it is
            // copied.
            gl.finish();
            let drawn = Instant::now();
            gl.pixel_store_i(PACK_REVERSE_ROW_ORDER_ANGLE, 1);
            let written = self
                .picture
                .write_with(width, height, |pixels| read(pixels).then(|| shows(pixels)));
            gl.pixel_store_i(PACK_REVERSE_ROW_ORDER_ANGLE, 0);
            (drawn, written)
        } else {
            self.pixels.resize(width as usize * height as usize * 4, 0);
            let done = read(&mut self.pixels);
            (Instant::now(), self.turn_over(width, height, done))
        };
        if !written {
            self.direct = Some(Read::Engine);
            delegate.note(
                "reading a picture as the game wants it failed: they are read the engine's way \
                 (slower) from now on"
                    .into(),
            );
            return None;
        }
        Some((drawn, Instant::now()))
    }

    /// How pictures are read: asked of the engine's graphics `gl` the first time.
    fn way(&mut self, gl: &dyn gleam::gl::Gl, delegate: &Delegate) -> Read {
        if let Some(way) = self.direct {
            return way;
        }
        let way = Read::of(gl);
        if way == Read::Engine {
            delegate.note(format!(
                "pictures are read the engine's way (slower): its graphics ({}) cannot hand them \
                 over as BGRA",
                gl.get_string(gleam::gl::VERSION)
            ));
        }
        self.direct = Some(way);
        way
    }

    /// Hand over the picture read into `pixels` (when `done`), its rows turned over: OpenGL's
    /// go bottom to top. Whether it was handed over.
    fn turn_over(&mut self, width: u32, height: u32, done: bool) -> bool {
        let visible = done && shows(&self.pixels);
        let row = width as usize * 4;
        let pixels = &self.pixels;
        self.picture.write_with(width, height, |into| {
            done.then(|| {
                for (to, from) in into
                    .chunks_exact_mut(row)
                    .zip(pixels.chunks_exact(row).rev())
                {
                    to.copy_from_slice(from);
                }
                visible
            })
        })
    }
}

/// How many errors a driver may have left in OpenGL's error flag, cleared before a read.
const MAX_STALE_ERRORS: usize = 8;

/// Clear what earlier drawing left in `gl`'s error flag.
fn clear_errors(gl: &dyn gleam::gl::Gl) {
    for _ in 0..MAX_STALE_ERRORS {
        if gl.get_error() == gleam::gl::NO_ERROR {
            break;
        }
    }
}

/// How the host reads the engine's pictures ([`Canvas::read_direct`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Read {
    /// As BGRA, top row first, straight into the shared memory (ANGLE).
    Straight,
    /// As BGRA, the rows turned over as they are handed over (desktop OpenGL).
    Turned,
    /// The engine's own way.
    Engine,
}

impl Read {
    /// What the engine's graphics `gl` (current) can do.
    pub(super) fn of(gl: &dyn gleam::gl::Gl) -> Read {
        use gleam::gl;
        let version = gl.get_string(gl::VERSION);
        // OpenGL ES 3 and desktop OpenGL 3 name their extensions one by one; older ones in
        // one string.
        let mut count = [0];
        // SAFETY: one integer, into an array of one.
        unsafe { gl.get_integer_v(gl::NUM_EXTENSIONS, &mut count) };
        let mut names: Vec<String> = (0..count[0].max(0) as u32)
            .map(|index| gl.get_string_i(gl::EXTENSIONS, index))
            .collect();
        if names.is_empty() {
            names = gl
                .get_string(gl::EXTENSIONS)
                .split_whitespace()
                .map(str::to_owned)
                .collect();
        }
        clear_errors(gl);
        let has = |name: &str| names.iter().any(|n| n == name);
        if !version.starts_with("OpenGL ES") {
            // BGRA is desktop OpenGL's own (1.2 on).
            Read::Turned
        } else if !has("GL_EXT_read_format_bgra") {
            Read::Engine
        } else if has("GL_ANGLE_pack_reverse_row_order") {
            Read::Straight
        } else {
            Read::Turned
        }
    }
}

/// Whether anything in `bgra` (premultiplied BGRA) shows: a pixel not fully transparent. Stops
/// at the first.
pub(super) fn shows(bgra: &[u8]) -> bool {
    let (words, rest) = bgra.as_chunks::<8>();
    // The alpha of two pixels in each eight bytes.
    words
        .iter()
        .any(|word| u64::from_le_bytes(*word) & 0xff00_0000_ff00_0000 != 0)
        || rest.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0)
}
