// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The C functions a server calls the anti-cheat library through, and their safe wrapper.
//!
//! The library exports the five functions of [`Functions`] under the names of [`names`]. They
//! only pass bytes: the library never calls the server, neither side keeps a pointer after a call
//! returns, and all five are called from one thread at a time. [`Library::start`] asks the version
//! first and calls nothing else of a library that speaks another one.

use crate::codec::Malformed;
use crate::{INTERFACE_VERSION, Observation, RECORD_MAX, Signal};

/// The names the functions are exported under.
pub mod names {
    pub const VERSION: &str = "romevi_guard_version";
    pub const INIT: &str = "romevi_guard_init";
    pub const FEED: &str = "romevi_guard_feed";
    pub const POLL: &str = "romevi_guard_poll";
    pub const SHUTDOWN: &str = "romevi_guard_shutdown";
}

/// What a call answers when it worked.
pub const OK: i32 = 0;
/// The bytes given do not read.
pub const MALFORMED: i32 = -1;
/// The buffer given is shorter than the record; the record is kept for the next call.
pub const TOO_SMALL: i32 = -2;
/// The library cannot go on.
pub const FAILED: i32 = -3;

/// The library's functions.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Functions {
    /// Its [`INTERFACE_VERSION`]. May be called before anything else.
    pub version: extern "C" fn() -> u32,
    /// Starts it with its configuration (bytes the server does not read): [`OK`] or an error.
    pub init: unsafe extern "C" fn(config: *const u8, length: usize) -> i32,
    /// Takes one encoded [`Observation`]: [`OK`] or an error.
    pub feed: unsafe extern "C" fn(record: *const u8, length: usize) -> i32,
    /// Writes the next encoded [`Signal`] to `out`: its length, 0 when there is none, or an
    /// error. A buffer of [`RECORD_MAX`] bytes always suffices.
    pub poll: unsafe extern "C" fn(out: *mut u8, capacity: usize) -> i32,
    /// Ends it. Only `version` and `init` may be called after.
    pub shutdown: extern "C" fn(),
}

/// Why a library was not started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// It speaks this other version.
    Version(u32),
    /// Its `init` answered this.
    Refused(i32),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Version(found) => write!(
                f,
                "it speaks interface version {found}, this server {INTERFACE_VERSION}"
            ),
            StartError::Refused(code) => write!(f, "it did not start (code {code})"),
        }
    }
}

impl std::error::Error for StartError {}

/// Why a started library's call failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallError {
    /// The library's own answer.
    Code(i32),
    /// It wrote something that is not a signal.
    Signal(Malformed),
}

/// A started library. Dropping it shuts the library down.
pub struct Library {
    functions: Functions,
    buffer: Vec<u8>,
}

impl Library {
    /// Starts the library behind `functions`, when it speaks this version.
    ///
    /// # Safety
    ///
    /// `functions` must be a library's own, as [`Functions`] describes them, callable for as long
    /// as the returned value lives, and used by nothing else meanwhile.
    pub unsafe fn start(functions: Functions, config: &[u8]) -> Result<Self, StartError> {
        let version = (functions.version)();
        if version != INTERFACE_VERSION {
            return Err(StartError::Version(version));
        }
        // SAFETY: the caller vouches for the function; the pointer and length are one slice's.
        match unsafe { (functions.init)(config.as_ptr(), config.len()) } {
            OK => Ok(Self {
                functions,
                buffer: vec![0; RECORD_MAX],
            }),
            code => Err(StartError::Refused(code)),
        }
    }

    /// Hands the library one observation.
    pub fn feed(&mut self, observation: &Observation) -> Result<(), CallError> {
        let record = observation.encode().ok_or(CallError::Code(MALFORMED))?;
        // SAFETY: `start`'s caller vouches for the function; the pointer and length are one
        // vector's, alive over the call.
        match unsafe { (self.functions.feed)(record.as_ptr(), record.len()) } {
            OK => Ok(()),
            code => Err(CallError::Code(code)),
        }
    }

    /// The next signal, or none for now.
    pub fn poll(&mut self) -> Result<Option<Signal>, CallError> {
        let (out, capacity) = (self.buffer.as_mut_ptr(), self.buffer.len());
        // SAFETY: `start`'s caller vouches for the function, which writes within `capacity`.
        let written = unsafe { (self.functions.poll)(out, capacity) };
        let length = usize::try_from(written).map_err(|_| CallError::Code(written))?;
        if length == 0 {
            return Ok(None);
        }
        let record = self
            .buffer
            .get(..length)
            .ok_or(CallError::Signal(Malformed::Form))?;
        Signal::decode(record).map(Some).map_err(CallError::Signal)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        (self.functions.shutdown)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub;

    extern "C" fn newer() -> u32 {
        INTERFACE_VERSION + 1
    }

    unsafe extern "C" fn refuses(_: *const u8, _: usize) -> i32 {
        FAILED
    }

    unsafe extern "C" fn too_long(_: *mut u8, _: usize) -> i32 {
        i32::MAX
    }

    unsafe extern "C" fn nonsense(out: *mut u8, capacity: usize) -> i32 {
        assert!(capacity >= 1);
        // SAFETY: the buffer holds `capacity` bytes, one at least.
        unsafe { out.write(1) };
        1
    }

    fn start(functions: Functions) -> Result<Library, StartError> {
        // SAFETY: the stub's functions and the ones above keep to what `Functions` says.
        unsafe { Library::start(functions, b"") }
    }

    #[test]
    fn a_library_of_another_version_is_not_started() {
        // `init` would answer FAILED: the version is judged before it is asked.
        let library = start(Functions {
            version: newer,
            init: refuses,
            ..stub::FUNCTIONS
        });
        let version = INTERFACE_VERSION + 1;
        assert_eq!(library.err(), Some(StartError::Version(version)));
    }

    #[test]
    fn a_library_that_does_not_start_says_so() {
        let library = start(Functions {
            init: refuses,
            ..stub::FUNCTIONS
        });
        assert_eq!(library.err(), Some(StartError::Refused(FAILED)));
    }

    #[test]
    fn what_is_not_a_signal_is_an_error() {
        let polls: [unsafe extern "C" fn(*mut u8, usize) -> i32; 2] = [too_long, nonsense];
        for poll in polls {
            let functions = Functions {
                poll,
                ..stub::FUNCTIONS
            };
            let mut library = start(functions).ok().unwrap();
            assert_eq!(library.poll(), Err(CallError::Signal(Malformed::Form)));
        }
    }
}
