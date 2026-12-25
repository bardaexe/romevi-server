// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pictures on their way from the graphics card. The card copies a picture into a buffer when it
//! gets to it, which behind a game that keeps it busy may be many milliseconds later: the main loop
//! goes on meanwhile, and the next picture may be begun before this one is there. (Desktop OpenGL;
//! what the engine draws with elsewhere is read at once, [`super::canvas`].)

use gleam::gl::{self, Gl};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// The most pictures on their way at once.
const MOST: usize = 2;
/// A pixel's bytes.
const PIXEL_BYTES: usize = 4;

/// One picture on its way.
struct Reading {
    buffer: gl::GLuint,
    fence: gl::GLsync,
    size: (u32, u32),
    /// What it is of, and when it was begun ([`romevi_nui::shm::clock`]).
    state: u32,
    begun: u64,
    asked: Instant,
}

/// A picture that has come: its rows, bottom one first, as the card wrote them.
pub(super) struct Come<'a> {
    pub(super) rows: &'a [u8],
    pub(super) size: (u32, u32),
    pub(super) state: u32,
    pub(super) begun: u64,
    /// How long it was on its way.
    pub(super) took: Duration,
}

#[derive(Default)]
pub(super) struct Readings {
    waiting: VecDeque<Reading>,
    /// Buffers to use again, and the bytes each holds.
    free: Vec<(gl::GLuint, usize)>,
}

impl Readings {
    /// Whether another may be asked for.
    pub(super) fn room(&self) -> bool {
        self.waiting.len() < MOST
    }

    pub(super) fn any(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Ask for the picture drawn (`gl` current, bound to be read), `size` large. `false` when the
    /// graphics refuse.
    pub(super) fn ask(
        &mut self,
        gl: &dyn Gl,
        size: (u32, u32),
        (state, begun): (u32, u64),
    ) -> bool {
        let bytes = size.0 as usize * size.1 as usize * PIXEL_BYTES;
        let (buffer, holds) = self
            .free
            .pop()
            .unwrap_or_else(|| (gl.gen_buffers(1).first().copied().unwrap_or(0), 0));
        gl.bind_buffer(gl::PIXEL_PACK_BUFFER, buffer);
        if holds != bytes {
            let length = bytes as gl::GLsizeiptr;
            gl.buffer_data_untyped(
                gl::PIXEL_PACK_BUFFER,
                length,
                std::ptr::null(),
                gl::STREAM_READ,
            );
        }
        // SAFETY: the buffer bound holds the whole picture.
        unsafe {
            gl.read_pixels_into_pbo(
                0,
                0,
                size.0 as i32,
                size.1 as i32,
                gl::BGRA,
                gl::UNSIGNED_BYTE,
            );
        }
        gl.bind_buffer(gl::PIXEL_PACK_BUFFER, 0);
        let fence = gl.fence_sync(gl::SYNC_GPU_COMMANDS_COMPLETE, 0);
        gl.flush();
        if buffer == 0 || fence.is_null() || gl.get_error() != gl::NO_ERROR {
            gl.delete_buffers(&[buffer]);
            return false;
        }
        self.waiting.push_back(Reading {
            buffer,
            fence,
            size,
            state,
            begun,
            asked: Instant::now(),
        });
        true
    }

    /// Give `take` the oldest picture on its way if it has come (`gl` current). Whether it has.
    /// Nothing is waited for: the driver's own wait keeps a processor busy.
    pub(super) fn collect(&mut self, gl: &dyn Gl, take: impl FnOnce(Come)) -> bool {
        let Some(first) = self.waiting.front() else {
            return false;
        };
        let answer = gl.client_wait_sync(first.fence, 0, 0);
        if answer == gl::TIMEOUT_EXPIRED {
            return false;
        }
        let Some(come) = self.waiting.pop_front() else {
            return false;
        };
        gl.delete_sync(come.fence);
        let bytes = come.size.0 as usize * come.size.1 as usize * PIXEL_BYTES;
        gl.bind_buffer(gl::PIXEL_PACK_BUFFER, come.buffer);
        let length = bytes as gl::GLsizeiptr;
        let rows = gl.map_buffer_range(gl::PIXEL_PACK_BUFFER, 0, length, gl::MAP_READ_BIT);
        if !rows.is_null() {
            take(Come {
                // SAFETY: the buffer holds that many bytes, mapped until after `take`; the card
                // has written them (the fence passed) and writes them again only when asked.
                rows: unsafe { std::slice::from_raw_parts(rows.cast::<u8>(), bytes) },
                size: come.size,
                state: come.state,
                begun: come.begun,
                took: come.asked.elapsed(),
            });
            gl.unmap_buffer(gl::PIXEL_PACK_BUFFER);
        }
        gl.bind_buffer(gl::PIXEL_PACK_BUFFER, 0);
        self.free.push((come.buffer, bytes));
        true
    }
}
