// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives, the game's voice, its text on the screen and its other in-game calls through the
//! host: the game runs them, never this library.
use romevi_natives::bridge::{read_answer, write_call};
use romevi_script::Game;
use serde_json::Value;
use std::sync::{Mutex, PoisonError};

/// The host's callback for natives. Operation 1 runs a game native for a resource's script:
/// `hash` is the native's hash, the input is the resource's name and the arguments, in the wire
/// form of `romevi_natives` and the bytes of `romevi_natives::bridge`, and the output is its
/// results the same way, or the reason when the game refused or the native failed. Operation 2 calls the game's voice the same way, `hash` saying which call
/// (`Game::voice`), operation 3 the game's text on the screen (`Game::screen_text`),
/// operation 4 a game movie (`Game::gfx`, `hash` saying which call of
/// `romevi_session::gfx::calls`), operation 5 asks for the map's own props near a place
/// (`Game::map_props`, `hash` 0), and operation 6 for a car's gears
/// (`Game::drivetrain`, `hash` 0); a host without one refuses. It returns the length of what it wrote, or a
/// negative number on failure; the output buffer has 64 KiB. It is called synchronously, and
/// must not call back into this library.
pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize;

/// Run a native.
const INVOKE: u32 = 1;
/// Call the game's voice.
const VOICE: u32 = 2;
/// Call the game's text on the screen.
const SCREEN_TEXT: u32 = 3;
/// Call a game movie.
const GFX: u32 = 4;
/// Find the map's own props near a place.
const MAP_PROPS: u32 = 5;
/// Read a car's gears.
const DRIVETRAIN: u32 = 6;
/// The room for a native's answer: the 64 KiB the bridge's contract promises the host.
const REPLY: usize = 64 * 1024;

/// The host's bridge, as the game in-game functions run in.
pub(crate) struct Bridge {
    host: NativeBridge,
    /// The room calls are written in, kept from one to the next.
    room: Mutex<Room>,
}

/// The bytes of one call: what the host is given, and [`REPLY`] bytes for what it answers.
struct Room {
    input: Vec<u8>,
    output: Box<[u8]>,
}

impl Bridge {
    pub(crate) fn new(host: NativeBridge) -> Self {
        let room = Room {
            input: Vec::new(),
            output: vec![0; REPLY].into_boxed_slice(),
        };
        Self {
            host,
            room: Mutex::new(room),
        }
    }

    /// One call of the bridge with `input`: what it wrote into `output`, or why nothing usable
    /// came back.
    fn call<'a>(
        &self,
        operation: u32,
        hash: u64,
        input: &[u8],
        output: &'a mut [u8],
    ) -> Result<&'a [u8], String> {
        // SAFETY: the host guarantees the callback it gave; both buffers are initialised,
        // disjoint, and live for the whole synchronous call, with their true lengths.
        let written = unsafe {
            (self.host)(
                operation,
                hash,
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                output.len(),
            )
        };
        let Ok(written) = usize::try_from(written) else {
            return Err("host refused native".to_owned());
        };
        output
            .get(..written)
            .ok_or_else(|| "host native reply exceeds capacity".to_owned())
    }

    /// `operation` of the host for `resource`'s script, with `args`: the results, or why not.
    fn results(
        &self,
        operation: u32,
        resource: &str,
        hash: u64,
        args: &[Value],
    ) -> Result<Vec<Value>, String> {
        // Calls come one at a time; what a panic left in the room is written over.
        let mut room = self.room.lock().unwrap_or_else(PoisonError::into_inner);
        let Room { input, output } = &mut *room;
        input.clear();
        write_call(input, resource, args).map_err(|error| error.to_string())?;
        let reply = self.call(operation, hash, input, output)?;
        read_answer(reply).unwrap_or_else(|_| Err("host native reply is malformed".to_owned()))
    }
}

impl Game for Bridge {
    fn invoke(&self, resource: &str, hash: u64, args: Vec<Value>) -> Result<Vec<Value>, String> {
        self.results(INVOKE, resource, hash, &args)
    }

    fn voice(&self, resource: &str, which: u64, args: Vec<Value>) -> Result<Vec<Value>, String> {
        self.results(VOICE, resource, which, &args)
    }

    fn screen_text(
        &self,
        resource: &str,
        which: u64,
        args: Vec<Value>,
    ) -> Result<Vec<Value>, String> {
        self.results(SCREEN_TEXT, resource, which, &args)
    }

    fn gfx(&self, resource: &str, which: u64, args: Vec<Value>) -> Result<Vec<Value>, String> {
        self.results(GFX, resource, which, &args)
    }

    fn map_props(&self, resource: &str, args: Vec<Value>) -> Result<Vec<Value>, String> {
        self.results(MAP_PROPS, resource, 0, &args)
    }

    fn drivetrain(&self, resource: &str, args: Vec<Value>) -> Result<Vec<Value>, String> {
        self.results(DRIVETRAIN, resource, 0, &args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A host whose answer is picked by the hash.
    unsafe extern "C" fn host(
        _: u32,
        hash: u64,
        _: *const u8,
        _: usize,
        output: *mut u8,
        capacity: usize,
    ) -> isize {
        let reply: &[u8] = match hash {
            1 => return -1,
            2 => return capacity as isize + 1,
            // The bytes of an answer: `romevi_natives::bridge`.
            3 => b"\x01no",
            4 => b"{}",
            _ => b"\0\x02\0\0\0\x02\x01",
        };
        // SAFETY: the bridge passes `capacity` writable bytes, more than any reply here.
        unsafe { std::ptr::copy_nonoverlapping(reply.as_ptr(), output, reply.len()) };
        reply.len() as isize
    }

    #[test]
    fn the_bridge_s_answers_become_results_or_reasons() {
        let bridge = Bridge::new(host);
        let invoke = |hash| bridge.invoke("hud", hash, vec![json!(1)]);
        assert_eq!(invoke(1), Err("host refused native".to_owned()));
        assert_eq!(
            invoke(2),
            Err("host native reply exceeds capacity".to_owned())
        );
        assert_eq!(invoke(3), Err("no".to_owned()));
        assert_eq!(invoke(4), Err("host native reply is malformed".to_owned()));
        assert_eq!(invoke(5), Ok(vec![json!(true), json!(false)]));
        // The map's props and a car's drivetrain go the same way.
        assert_eq!(
            bridge.map_props("hud", vec![json!(1)]),
            Ok(vec![json!(true), json!(false)])
        );
        assert_eq!(
            bridge.drivetrain("hud", vec![json!("1")]),
            Ok(vec![json!(true), json!(false)])
        );
    }
}
