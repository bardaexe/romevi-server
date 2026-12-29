// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The state's side of a recording: the hook its threads have while they are recorded, and the
//! recordings whose threads run on this processor thread now.

use super::{
    Recorder,
    tree::{Calls, Function, Key, Place, Tree},
};
use mlua::{Lua, Thread, lua_State};
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::{CStr, c_char, c_int, c_void},
    sync::Once,
};

/// Lua's number for a return in a hook (`LUA_HOOKRET`, lua.h); the others here are calls.
const RETURN: c_int = 1;

/// What Lua calls a function that was called from a list, or by a key that is no plain word.
const NO_NAMES: [&str; 2] = ["integer index", "?"];

/// The shim's `Moment`: a call or a return.
#[repr(C)]
struct Moment {
    global: *const c_void,
    thread: *const c_void,
    frame: *const c_void,
    caller: *const c_void,
    function: *const c_void,
    line: c_int,
    kind: c_int,
}

/// The shim's `Described`.
#[repr(C)]
struct Described {
    source: *const c_char,
    source_size: usize,
    name: *const c_char,
}

type OnMoment = unsafe extern "C" fn(*mut lua_State, *const Moment) -> bool;

unsafe extern "C-unwind" {
    fn romevi_pluto_on_moment(tell: OnMoment);
    fn romevi_pluto_record(from: *mut lua_State) -> *const c_void;
    fn romevi_pluto_unrecord(state: *mut lua_State);
    fn romevi_pluto_top_frame(state: *mut lua_State) -> *const c_void;
    fn romevi_pluto_caller(state: *mut lua_State, frame: *const c_void) -> *const c_void;
    fn romevi_pluto_function(frame: *const c_void, line: *mut c_int) -> *const c_void;
    fn romevi_pluto_describe(state: *mut lua_State, frame: *const c_void, out: *mut Described);
}

/// A recording whose threads run now.
struct Active {
    /// Its state's address.
    global: usize,
    tree: Box<Tree>,
}

thread_local! {
    /// The recordings running on this thread, one within the other: a resource calls another's
    /// export, and that one may call back. The state of the last run is the one that speaks.
    static ACTIVE: RefCell<Vec<Active>> = const { RefCell::new(Vec::new()) };
}

/// The calls of one Pluto thread, read from it.
struct Frames(*mut lua_State);

impl Calls for Frames {
    fn up_to(&mut self, frame: usize, most: usize) -> Vec<(usize, Key)> {
        // From the innermost out: the last ones are the bottom.
        let mut found = VecDeque::new();
        let mut next = frame as *const c_void;
        while !next.is_null() {
            let mut line = 0;
            // SAFETY: `frame` is a call under way of this thread, which does not run meanwhile
            // (it is in its hook, or not resumed yet), and so is each one below it.
            let function = unsafe { romevi_pluto_function(next, &mut line) };
            let key = Key {
                address: function as usize,
                line,
            };
            if found.len() >= most {
                found.pop_front();
            }
            found.push_back((next as usize, key));
            // SAFETY: as above.
            next = unsafe { romevi_pluto_caller(self.0, next) };
        }
        found.into_iter().rev().collect()
    }

    fn describe(&mut self, frame: usize) -> Function {
        let mut out = Described {
            source: std::ptr::null(),
            source_size: 0,
            name: std::ptr::null(),
        };
        let mut line = 0;
        // SAFETY: `frame` is a call under way of this thread, as in `up_to`; asking for its source
        // and name neither raises nor touches the stack.
        unsafe {
            romevi_pluto_describe(self.0, frame as *const c_void, &mut out);
            romevi_pluto_function(frame as *const c_void, &mut line);
        }
        // SAFETY: both point into strings of the state that the call keeps alive, or are null; the
        // name ends in a zero.
        let (source, name) = unsafe {
            (
                (!out.source.is_null())
                    .then(|| std::slice::from_raw_parts(out.source.cast::<u8>(), out.source_size)),
                (!out.name.is_null()).then(|| CStr::from_ptr(out.name)),
            )
        };
        Function {
            name: name
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| !NO_NAMES.contains(&name.as_str()))
                .unwrap_or_default(),
            source: String::from_utf8_lossy(source.unwrap_or_default()).into_owned(),
            line,
        }
    }
}

/// A recorded thread called something or returned. False when its state is recorded no more.
///
/// # Safety
/// Called by the shim's hook only, with the running thread and a moment that lives for the call.
unsafe extern "C" fn on_moment(state: *mut lua_State, moment: *const Moment) -> bool {
    // SAFETY: the shim's word, above.
    let moment = unsafe { &*moment };
    let place = Place {
        thread: moment.thread as usize,
        frame: moment.frame as usize,
        caller: (!moment.caller.is_null()).then_some(moment.caller as usize),
    };
    // Nothing in here runs a script, so the hook is never called within itself.
    ACTIVE
        .try_with(|active| {
            let mut active = active.try_borrow_mut().ok()?;
            let global = moment.global as usize;
            let tree = &mut active.iter_mut().rfind(|one| one.global == global)?.tree;
            if moment.kind == RETURN {
                tree.returned(place);
            } else {
                let key = Key {
                    address: moment.function as usize,
                    line: moment.line,
                };
                tree.called(place, key, &mut Frames(state));
            }
            Some(())
        })
        .is_ok_and(|told| told.is_some())
}

/// `run`, which resumes `thread`, with its calls going to `recorder`'s recording.
pub(super) fn recorded<T>(
    recorder: &Recorder,
    lua: &Lua,
    thread: &Thread,
    run: impl FnOnce() -> T,
) -> T {
    static TOLD: Once = Once::new();
    // SAFETY: stores the address of a function that lives as long as the program.
    TOLD.call_once(|| unsafe { romevi_pluto_on_moment(on_moment) });
    let mut global = std::ptr::null();
    // SAFETY: the callback runs protected with the thread alone on the stack; it sets that
    // thread's hook, which any thread that is not running may be given.
    let hooked = unsafe {
        lua.exec_raw::<()>(thread, |state| {
            global = romevi_pluto_record(state);
        })
    };
    if hooked.is_err() || global.is_null() {
        return run();
    }
    let _running = Running::enter(recorder, global as usize, thread);
    run()
}

/// A recorded run of a thread; it ends when this is dropped, also when the run panics.
struct Running<'run> {
    recorder: &'run Recorder,
    thread: &'run Thread,
    /// How many runs of the same recording were under way before it; none when the recording is
    /// not to be had.
    before: Option<usize>,
    global: usize,
}

impl<'run> Running<'run> {
    fn enter(recorder: &'run Recorder, global: usize, thread: &'run Thread) -> Self {
        let state = thread.to_pointer().cast_mut().cast::<lua_State>();
        // SAFETY: the thread is alive (`thread` holds it) and does not run yet.
        let top = unsafe { romevi_pluto_top_frame(state) };
        let before = ACTIVE.with_borrow_mut(|active| {
            if !active.iter().any(|one| one.global == global) {
                let tree = recorder.take()?;
                active.push(Active { global, tree });
            }
            let tree = &mut active.iter_mut().rfind(|one| one.global == global)?.tree;
            let before = tree.depth();
            let top = (!top.is_null()).then_some(top as usize);
            tree.enter(state as usize, top, &mut Frames(state));
            Some(before)
        });
        Self {
            recorder,
            thread,
            before,
            global,
        }
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Some(before) = self.before {
            ACTIVE.with_borrow_mut(|active| {
                let Some(at) = active.iter().rposition(|one| one.global == self.global) else {
                    return;
                };
                active[at].tree.leave(before);
                if before == 0 {
                    self.recorder.keep(Some(active.remove(at).tree));
                }
            });
        }
        let state = self.thread.to_pointer().cast_mut().cast::<lua_State>();
        // SAFETY: the thread is alive (`thread` holds it) and runs no more; only its hook is set.
        unsafe { romevi_pluto_unrecord(state) };
    }
}
