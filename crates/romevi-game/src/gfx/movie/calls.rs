// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is done with a movie once it exists: hold it, advance and capture it, set, get and
//! invoke under its root, shut its rendering down and release it.

use std::ffi::{CStr, CString};

use super::super::value::{self, Plain, Value};
use super::super::{Engine, guarded};
use super::{
    CATCH_UP_FRAMES, Definition, EXTENSIONS, Failure, Movie, SET_STICKY, Viewport, layout,
};

/// Capture only when something changed, as the game's frame does.
const ON_CHANGE_ONLY: u8 = 1;
/// The most arguments an invoke takes (the player keeps up to ten on its stack).
pub const MOST_ARGUMENTS: usize = 10;

/// A path under the movie's root as the player takes it: it starts from the movie's main timeline,
/// which is named `root`. Without the name the player finds nothing.
pub(crate) fn path_text(path: &str) -> Result<CString, Failure> {
    CString::new(format!("root.{path}")).map_err(|_| Failure::BadPath)
}

/// A C string at `address`, at most [`value::MOST_TEXT`] bytes, read in the guard.
///
/// # Safety
/// Inside a guarded call; `address` is a string the player gave.
unsafe fn read_text(address: u64) -> Option<String> {
    // SAFETY: the caller's promise; the read stops at the NUL or the limit.
    let bytes = unsafe {
        let start = address as *const u8;
        let mut length = 0;
        while length < value::MOST_TEXT && start.add(length).read() != 0 {
            length += 1;
        }
        std::slice::from_raw_parts(start, length)
    };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// The word at `address`.
///
/// # Safety
/// Inside a guarded call; `address` is a managed string the player gave.
unsafe fn read_word(address: u64) -> u64 {
    // SAFETY: the caller's promise.
    unsafe { (address as *const u64).read_unaligned() }
}

impl Movie {
    /// The steps the game takes after making an instance (`+0x40420F0`), the external interface
    /// left out.
    ///
    /// # Safety
    /// On the thread that will advance the movie; the movie is new and ours.
    pub(super) unsafe fn first_steps(
        &self,
        engine: &Engine,
        viewport: &Viewport,
    ) -> Result<(), Failure> {
        let read = |address| engine.image.read_u64(address).unwrap_or(0);
        if read(self.address) != engine.at(super::super::MOVIE_TABLE) {
            return Err(Failure::UnknownClass("instance"));
        }
        if self.root == 0 || read(self.root) != engine.at(super::super::ROOT_TABLE) {
            return Err(Failure::UnknownClass("root"));
        }
        let version = engine.image.read::<1>(self.root + layout::AVM_VERSION);
        if version != Some([layout::AS3]) {
            return Err(Failure::NotActionScript3);
        }
        // SAFETY: the caller's promise.
        unsafe { self.hold(engine)? };
        // SAFETY: as above; the game's order: the setting, the extensions, the background, the
        // viewport, one advance.
        let steps = unsafe { self.first_calls(engine, viewport) };
        // SAFETY: as above.
        let let_go = unsafe { self.let_go(engine) };
        steps.and(let_go)
    }

    /// [`Movie::first_steps`]' calls, the movie held.
    ///
    /// # Safety
    /// As [`Movie::first_steps`], the movie held by the calling thread.
    unsafe fn first_calls(&self, engine: &Engine, viewport: &Viewport) -> Result<(), Failure> {
        let setting = engine.at(super::super::MOVIE_SETTING.function);
        let alpha = engine.at(super::super::MOVIE_BACKGROUND_ALPHA.function);
        let advance = engine.at(super::super::MOVIE_ADVANCE.function);
        // SAFETY: the checked slot's function on the checked instance.
        unsafe {
            guarded(&mut || {
                let setting: unsafe extern "C" fn(u64, u32) = std::mem::transmute(setting as usize);
                setting(self.address, 0);
            })
        }?;
        for name in EXTENSIONS {
            // SAFETY: the caller's promise.
            unsafe { self.set_text_path(engine, name, &Plain::Bool(true))? };
        }
        // SAFETY: as above.
        unsafe {
            guarded(&mut || {
                let alpha: unsafe extern "C" fn(u64, f32) = std::mem::transmute(alpha as usize);
                alpha(self.address, 0.0);
            })
        }?;
        // SAFETY: the caller's promise.
        unsafe { self.place(engine, viewport)? };
        // SAFETY: as above.
        unsafe {
            guarded(&mut || {
                let advance: unsafe extern "C" fn(u64, f32, u32, u8) -> f32 =
                    std::mem::transmute(advance as usize);
                advance(self.address, 0.0, CATCH_UP_FRAMES, 1);
            })
        }
        .map_err(Failure::from)
    }

    /// The calling thread becomes the movie's capture thread, as the game's movie lock does
    /// (`+0x4E735D0`). The player's id of a thread is Windows's (`+0x4E73670` keeps what
    /// `GetCurrentThreadId` answers); a game runtime may put its own function there, so it is
    /// asked of Windows here.
    ///
    /// # Safety
    /// The movie is live; no other thread holds it.
    pub unsafe fn hold(&self, engine: &Engine) -> Result<(), Failure> {
        let thread_id = u64::from(crate::image::lock::current_thread());
        let set = engine.at(super::super::MOVIE_CAPTURE_THREAD.function);
        // SAFETY: the checked function; the thread id is the calling thread's.
        unsafe {
            guarded(&mut || {
                let set: unsafe extern "C" fn(u64, u64) = std::mem::transmute(set as usize);
                set(self.address, thread_id);
            })
        }
        .map_err(Failure::from)
    }

    /// No thread holds the movie any more (`+0x4E71330`).
    ///
    /// # Safety
    /// The movie is live and held by the calling thread.
    pub unsafe fn let_go(&self, engine: &Engine) -> Result<(), Failure> {
        let set = engine.at(super::super::MOVIE_CAPTURE_THREAD.function);
        // SAFETY: the checked function.
        unsafe {
            guarded(&mut || {
                let set: unsafe extern "C" fn(u64, u64) = std::mem::transmute(set as usize);
                set(self.address, 0);
            })
        }
        .map_err(Failure::from)
    }

    /// Set the viewport.
    ///
    /// # Safety
    /// Held by the calling thread.
    pub unsafe fn place(&self, engine: &Engine, viewport: &Viewport) -> Result<(), Failure> {
        let set = engine.at(super::super::MOVIE_SET_VIEWPORT.function);
        // SAFETY: the checked function; the viewport lives through the call (the player copies it).
        unsafe {
            guarded(&mut || {
                let set: unsafe extern "C" fn(u64, *const Viewport) =
                    std::mem::transmute(set as usize);
                set(self.address, viewport);
            })
        }
        .map_err(Failure::from)
    }

    /// Advance by `seconds`, at most one frame of the movie's (as the game's `+0x590C90`), then
    /// capture for the render thread. The capture, for the draw list ([`super::super::draw`]).
    ///
    /// # Safety
    /// Held by the calling thread.
    pub unsafe fn advance(&self, engine: &Engine, seconds: f32) -> Result<u64, Failure> {
        let definition_of = engine.at(super::super::MOVIE_DEFINITION.function);
        let frame_rate = engine.at(super::super::DEFINITION_FRAME_RATE.function);
        let advance = engine.at(super::super::MOVIE_ADVANCE.function);
        let capture = engine.at(super::super::MOVIE_CAPTURE.function);
        let mut captured = 0u64;
        // SAFETY: the checked functions on the checked instance and its definition.
        unsafe {
            guarded(&mut || {
                let definition_of: unsafe extern "C" fn(u64) -> u64 =
                    std::mem::transmute(definition_of as usize);
                let frame_rate: unsafe extern "C" fn(u64) -> f32 =
                    std::mem::transmute(frame_rate as usize);
                let advance: unsafe extern "C" fn(u64, f32, u32, u8) -> f32 =
                    std::mem::transmute(advance as usize);
                let capture: unsafe extern "C" fn(u64, u8) -> u64 =
                    std::mem::transmute(capture as usize);
                let rate = frame_rate(definition_of(self.address));
                let step = if rate > 0.0 {
                    seconds.min(1.0 / rate)
                } else {
                    seconds
                };
                advance(self.address, step.max(0.0), CATCH_UP_FRAMES, 0);
                captured = capture(self.address, ON_CHANGE_ONLY);
            })
        }?;
        Ok(captured)
    }

    /// Set the variable or property at `path` under the root; whether the player took it.
    ///
    /// # Safety
    /// Held by the calling thread.
    pub unsafe fn set(&self, engine: &Engine, path: &str, plain: &Plain) -> Result<bool, Failure> {
        let path = path_text(path)?;
        // SAFETY: the caller's promise.
        unsafe { self.set_text_path(engine, &path, plain) }
    }

    unsafe fn set_text_path(
        &self,
        engine: &Engine,
        path: &CStr,
        plain: &Plain,
    ) -> Result<bool, Failure> {
        let text = value::text_of(plain);
        let value = Value::of(plain, text.as_deref());
        let set = engine.at(super::super::ROOT_SET.function);
        let mut taken = 0u8;
        // SAFETY: the checked function on the checked root; the path, the value and its text
        // live through the call (the player copies them).
        unsafe {
            guarded(&mut || {
                let set: unsafe extern "C" fn(u64, *const i8, *const Value, u32) -> u8 =
                    std::mem::transmute(set as usize);
                taken = set(self.root, path.as_ptr(), &value, SET_STICKY);
            })
        }?;
        Ok(taken != 0)
    }

    /// The value at `path` under the root; none when the player has none there.
    ///
    /// # Safety
    /// Held by the calling thread.
    pub unsafe fn get(&self, engine: &Engine, path: &str) -> Result<Option<Plain>, Failure> {
        let path = path_text(path)?;
        let get = engine.at(super::super::ROOT_GET.function);
        let release = engine.at(super::super::VALUE_RELEASE.rva);
        let mut found = None;
        // SAFETY: the checked functions on the checked root; the value is ours, let go after
        // reading when the player owns what it holds.
        unsafe {
            guarded(&mut || {
                let get: unsafe extern "C" fn(u64, *mut Value, *const i8) -> u8 =
                    std::mem::transmute(get as usize);
                let release: unsafe extern "C" fn(*mut Value, u64) =
                    std::mem::transmute(release as usize);
                let mut value = Value::empty();
                if get(self.root, &mut value, path.as_ptr()) != 0 {
                    found = Some(
                        value.plain(|address| read_word(address), |address| read_text(address)),
                    );
                }
                if value.managed() {
                    release(&mut value, value.data);
                }
            })
        }?;
        Ok(found)
    }

    /// Invoke the method at `path` with `arguments` (at most [`MOST_ARGUMENTS`]); what it
    /// returned, none when the player found no method.
    ///
    /// # Safety
    /// Held by the calling thread.
    pub unsafe fn invoke(
        &self,
        engine: &Engine,
        path: &str,
        arguments: &[Plain],
    ) -> Result<Option<Plain>, Failure> {
        let path = path_text(path)?;
        let arguments = &arguments[..arguments.len().min(MOST_ARGUMENTS)];
        let texts: Vec<Option<CString>> = arguments.iter().map(value::text_of).collect();
        let values: Vec<Value> = arguments
            .iter()
            .zip(&texts)
            .map(|(plain, text)| Value::of(plain, text.as_deref()))
            .collect();
        let invoke = engine.at(super::super::ROOT_INVOKE.function);
        let release = engine.at(super::super::VALUE_RELEASE.rva);
        let mut found = None;
        // SAFETY: the checked functions on the checked root; the arguments and their texts live
        // through the call; the result is ours, let go after reading when the player owns it.
        unsafe {
            guarded(&mut || {
                let invoke: unsafe extern "C" fn(
                    u64,
                    *const i8,
                    *mut Value,
                    *const Value,
                    u32,
                ) -> u8 = std::mem::transmute(invoke as usize);
                let release: unsafe extern "C" fn(*mut Value, u64) =
                    std::mem::transmute(release as usize);
                let mut result = Value::empty();
                let count = values.len() as u32;
                if invoke(
                    self.root,
                    path.as_ptr(),
                    &mut result,
                    values.as_ptr(),
                    count,
                ) != 0
                {
                    found = Some(
                        result.plain(|address| read_word(address), |address| read_text(address)),
                    );
                }
                if result.managed() {
                    release(&mut result, result.data);
                }
            })
        }?;
        Ok(found)
    }

    /// Ask the render thread to let go of the movie (without waiting), before the release. The
    /// render thread hears it when it next draws the movie, so the movie stays in the draw list
    /// until [`Self::is_shut_down`]; nothing of it is drawn any more.
    ///
    /// # Safety
    /// The movie is live and nothing advances or captures it any more.
    pub unsafe fn shut_down(&self, engine: &Engine) -> Result<(), Failure> {
        let shut = engine.at(super::super::MOVIE_SHUTDOWN.function);
        // SAFETY: the checked function on the checked instance.
        unsafe {
            guarded(&mut || {
                let shut: unsafe extern "C" fn(u64, u8) = std::mem::transmute(shut as usize);
                shut(self.address, 0);
            })
        }
        .map_err(Failure::from)
    }

    /// Whether the render thread has let go of the movie after [`Self::shut_down`]; at once for one
    /// it never drew.
    ///
    /// # Safety
    /// The movie is live.
    pub unsafe fn is_shut_down(&self, engine: &Engine) -> Result<bool, Failure> {
        let is_shut = engine.at(super::super::MOVIE_SHUT.function);
        let mut done = false;
        // SAFETY: the checked function on the checked instance.
        unsafe {
            guarded(&mut || {
                let is_shut: unsafe extern "C" fn(u64) -> u8 =
                    std::mem::transmute(is_shut as usize);
                done = is_shut(self.address) != 0;
            })
        }?;
        Ok(done)
    }

    /// Let our reference go (the player deletes the instance with the last one). The deletion waits
    /// for the render thread to let go, which it never does for a movie it no longer draws: the
    /// game would stand still.
    ///
    /// # Safety
    /// [`Self::is_shut_down`] said so, and the movie left the draw list frames ago.
    pub unsafe fn release(&self, engine: &Engine) {
        let release = engine.at(super::super::MOVIE_RELEASE.rva);
        // SAFETY: the checked function, on our reference.
        let _ = unsafe {
            guarded(&mut || {
                let release: unsafe extern "C" fn(u64) = std::mem::transmute(release as usize);
                release(self.address);
            })
        };
    }
}

impl Definition {
    /// One more reference of ours to a definition the game holds (a built-in movie's).
    ///
    /// # Safety
    /// `address` is a live definition.
    pub unsafe fn add_ref(engine: &Engine, address: u64) -> Result<Self, Failure> {
        let add = engine.at(super::super::ADD_REF.rva);
        // SAFETY: the checked function on a live counted object.
        unsafe {
            guarded(&mut || {
                let add: unsafe extern "C" fn(u64) = std::mem::transmute(add as usize);
                add(address);
            })
        }?;
        Ok(Self(address))
    }

    /// Let our reference go.
    ///
    /// # Safety
    /// No instance of ours made from it is still live.
    pub unsafe fn release(&self, engine: &Engine) {
        let release = engine.at(super::super::DEFINITION_RELEASE.rva);
        // SAFETY: the checked function, on our reference.
        let _ = unsafe {
            guarded(&mut || {
                let release: unsafe extern "C" fn(u64) = std::mem::transmute(release as usize);
                release(self.0);
            })
        };
    }
}
