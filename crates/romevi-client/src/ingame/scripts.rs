// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Lua in this game: the in-game functions servers send (`crate::ingame::mailbox`).
//!
//! The Lua runtime (`romevi-lua.dll`) is loaded when the server first sends an in-game
//! function. The framework's tick runs it once per frame (`tick`), and its natives run at
//! once in this game through `bridge`, checked like the ones the server sends; so do its calls
//! of the game's voice (`crate::voice::local`) and of its text on the screen
//! (`crate::ingame::screen_text`).
//!
//! The game ticks its scripts, and so the framework, on whichever of its worker threads is free:
//! one frame's tick may run on another OS thread than the last. There is one runtime for the
//! game ([`FUNCTIONS`]), so a function defined in one frame is there in the next whatever the
//! thread, and a run goes on every frame. The ticks never overlap (`attach::TICK` holds them
//! one at a time), and the runtime is only used under its lock.

use std::cell::Cell;
use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_script_loader::functions::Functions;
use serde_json::Value;

/// The Lua runtime's host: one for the game, whichever thread ticks.
static FUNCTIONS: Mutex<Functions> = Mutex::new(Functions::new());

thread_local! {
    /// The game the scripts' natives run in, for the length of one `tick`, on the thread that
    /// runs it: the runtime calls `bridge` back on that thread, inside the tick.
    static IMAGE: Cell<*const Image> = const { Cell::new(std::ptr::null()) };
}

/// Run the Lua frame of in-game functions. Once per frame, from the features' tick, with the
/// server's clock as scripts read it (`Timer.ServerNow`; none before the first view).
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub unsafe fn tick(image: &Image, server_clock: Option<u32>) {
    let mut frame = crate::ingame::mailbox::frame();
    // SAFETY: the caller's promise for the thread and scope.
    unsafe { take_back_fades(image, &frame) };
    // SAFETY: as above.
    unsafe { give_back_own_ped(image, &frame) };
    drop_texts(&frame);
    // The API objects a run is given are this game's handles for them.
    for packet in &mut frame.packets {
        if let romevi_session::packet::ToClient::Run { args, .. } = packet {
            // SAFETY: the caller's promise for the thread and scope.
            unsafe { crate::world::registry::arrive(image, args) };
        }
    }
    let turn = turn(&FUNCTIONS, frame.reset, |functions| {
        IMAGE.set(image);
        let turn = functions.turn(
            Some(bridge),
            frame.packets,
            frame.functions,
            &frame.keys,
            server_clock,
        );
        IMAGE.set(std::ptr::null());
        turn
    });
    for error in &turn.errors {
        tracing::warn!("in-game function: {error}");
    }
    crate::ingame::mailbox::said(turn.packets, turn.pages);
}

/// Whether the Lua runtime is loaded: resources' in-game functions may run.
pub(crate) fn running() -> bool {
    FUNCTIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_open()
}

/// The texts on the screen of a resource that stopped (`fn.forget`) go, and every resource's
/// when the session was taken back.
fn drop_texts(frame: &crate::ingame::mailbox::Frame) {
    if frame.reset {
        crate::ingame::screen_text::clear();
    }
    for packet in &frame.packets {
        if let romevi_session::packet::ToClient::Forget { resource } = packet {
            crate::ingame::screen_text::forget(resource);
        }
    }
}

/// How long the screen takes to come back from a fade a stopped resource left, in
/// milliseconds: quick, but not a flash.
const FADE_BACK_MS: u32 = 500;

/// The screen fades a resource that stopped (`fn.forget`) left asked for, or every resource's
/// when the session was taken back, revoked (`crate::game::natives::fades`).
///
/// # Safety
/// As [`tick`].
unsafe fn take_back_fades(image: &Image, frame: &crate::ingame::mailbox::Frame) {
    let mut left = Vec::new();
    if frame.reset {
        left.extend(crate::game::natives::fades::taken_back(None));
        crate::game::model_hold::forget(None);
    }
    for packet in &frame.packets {
        if let romevi_session::packet::ToClient::Forget { resource } = packet {
            left.extend(crate::game::natives::fades::taken_back(Some(resource)));
            crate::game::model_hold::forget(Some(resource));
        }
    }
    for (owner, kind) in left {
        let args = [
            serde_json::json!(owner),
            serde_json::json!(FADE_BACK_MS),
            serde_json::json!(kind),
        ];
        // SAFETY: the caller's promise for the thread and scope.
        let outcome = unsafe {
            crate::game::natives::run(
                image,
                crate::game::native!("_REVOKE_SCREEN_FADE_OUT"),
                &args,
            )
        };
        match outcome {
            Ok(_) => tracing::info!("in-game function: a screen fade left asked for taken back"),
            Err(why) => tracing::warn!("in-game function: a fade could not be taken back: {why}"),
        }
    }
}

/// What a resource that stopped (`fn.forget`) left changed of the player's own person, or every
/// resource's when the session was taken back, given back (`crate::game::natives::own_ped`).
///
/// # Safety
/// As [`tick`].
unsafe fn give_back_own_ped(image: &Image, frame: &crate::ingame::mailbox::Frame) {
    use crate::game::natives::own_ped;
    let mut left = Vec::new();
    if frame.reset {
        left.extend(own_ped::taken_back(None));
    }
    for packet in &frame.packets {
        if let romevi_session::packet::ToClient::Forget { resource } = packet {
            left.extend(own_ped::taken_back(Some(resource)));
        }
    }
    if left.is_empty() {
        return;
    }
    // SAFETY: the caller's promise for the thread and scope.
    let own =
        unsafe { crate::game::natives::run(image, crate::game::native!("PLAYER_PED_ID"), &[]) };
    let Some(ped) = own.ok().and_then(|results| results.into_iter().next()) else {
        return;
    };
    for setting in left {
        let (native, args) = own_ped::back(setting, &ped);
        // SAFETY: as above.
        match unsafe { crate::game::natives::run(image, native, &args) } {
            Ok(_) => tracing::info!("in-game function: the player's own {setting:?} given back"),
            Err(why) => tracing::warn!(
                "in-game function: the player's own {setting:?} could not be given back: {why}"
            ),
        }
    }
}

/// One frame of `functions`, whichever thread calls: the runtime starts over first when the
/// session was taken back. The ticks never overlap, so the lock is never waited for; one poisoned
/// by a panic in an earlier frame is taken all the same (the runtime has no half-done state the
/// next frame could trip over: each call into it is whole).
fn turn(
    functions: &Mutex<Functions>,
    reset: bool,
    run: impl FnOnce(&mut Functions) -> romevi_script_loader::functions::Turn,
) -> romevi_script_loader::functions::Turn {
    let mut functions = functions
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if reset {
        functions.close();
        // The runs that made them are gone with it.
        crate::pages::dui::clear();
    }
    run(&mut functions)
}

/// Who asked, when the name the runtime gives is no resource's.
const SCRIPT: &str = "an in-game function";

/// The bridge's operations: run a native, call the game's voice, its text on the screen, a
/// game movie, find the map's own props, and read a car's drivetrain.
const NATIVE: u32 = 1;
const VOICE: u32 = 2;
const SCREEN_TEXT: u32 = 3;
const GFX: u32 = 4;
const MAP_PROPS: u32 = 5;
const DRIVETRAIN: u32 = 6;

/// What a script's native call comes to: checked against the table, laid out, run.
fn run(resource: &str, hash: u64, args: &[Value]) -> Result<Vec<Value>, String> {
    let native = romevi_natives::table()
        .by_hash(hash)
        .ok_or_else(|| "this game build has no such native".to_owned())?;
    let image = IMAGE.get();
    if image.is_null() {
        // Checked all the same, so the script sees its own mistake first.
        let mut scratch = romevi_natives::Scratch::heap(native.scratch_bytes());
        romevi_natives::marshal(native, args, &mut scratch)
            .map_err(|failure| failure.to_string())?;
        return Err("natives run only from the game's frame".into());
    }
    crate::ingame::mailbox::ran(resource, native);
    // SAFETY: `IMAGE` is set on this thread only inside `tick`, whose caller promises the
    // scope, and the reference outlives it.
    unsafe { crate::game::natives::execute(&*image, resource, native, args) }
}

/// A search for the map's own props (`MapProp.FindNear`), only from the game's frame.
fn map_props(args: &[Value]) -> Result<Vec<Value>, String> {
    let image = IMAGE.get();
    if image.is_null() {
        return Err("the map's props are found only from the game's frame".into());
    }
    // SAFETY: as in `run`: set on this thread only inside `tick`, whose caller promises the
    // scope, and the reference outlives it.
    crate::world::map_props::near(unsafe { &*image }, args)
}

/// A car's gears (`Drivetrain.Read`), only from the game's frame.
fn drivetrain(args: &[Value]) -> Result<Vec<Value>, String> {
    let image = IMAGE.get();
    if image.is_null() {
        return Err("a car's drivetrain is read only from the game's frame".into());
    }
    // SAFETY: as in `run`: set on this thread only inside `tick`, whose caller promises the
    // scope, and the reference outlives it.
    crate::ingame::drivetrain::read(unsafe { &*image }, args)
}

/// The Lua runtime's way into the game (`romevi_script_plugin::native::NativeBridge`):
/// operation 1 runs the native `value` names for a resource, with `{"resource": …, "args":
/// […]}` as `input`, and writes its results to `output` as a JSON array, or `{"error": …}`
/// with the game's reason. Operation 2 is the game's voice call `value`, the same way, and
/// operation 3 the call `value` of its text on the screen, operation 4 the game movie call `value`
/// (`crate::gfx::local`), operation 5 a search for the map's own props, and operation 6 a car's
/// drivetrain. Nothing else is offered.
unsafe extern "C" fn bridge(
    operation: u32,
    value: u64,
    input: *const u8,
    input_len: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    if input.is_null() || output.is_null() {
        return -1;
    }
    // SAFETY: the runtime passes two live, initialised, disjoint buffers of these lengths
    // for the length of the call.
    let (input, output) = unsafe {
        (
            std::slice::from_raw_parts(input, input_len),
            std::slice::from_raw_parts_mut(output, capacity),
        )
    };
    answer(
        operation,
        value,
        input,
        output,
        |resource, value, args| match operation {
            VOICE => crate::voice::local(value, args),
            SCREEN_TEXT => crate::ingame::screen_text::call(resource, value, args),
            GFX => crate::gfx::local(resource, value, args),
            MAP_PROPS => map_props(args),
            DRIVETRAIN => drivetrain(args),
            _ => run(resource, value, args),
        },
    )
}

/// `bridge` without the game: `run` is what runs a native.
fn answer(
    operation: u32,
    value: u64,
    input: &[u8],
    output: &mut [u8],
    run: impl Fn(&str, u64, &[Value]) -> Result<Vec<Value>, String>,
) -> isize {
    #[derive(serde::Deserialize)]
    struct Named {
        resource: String,
        args: Vec<Value>,
    }
    let (resource, args) = match operation {
        NATIVE | VOICE | SCREEN_TEXT | GFX | MAP_PROPS | DRIVETRAIN => {
            match serde_json::from_slice::<Named>(input) {
                // The name is only a label for errors and the log; one that is not a resource's
                // name is not used.
                Ok(named) => match romevi_session::resource::check_name(&named.resource) {
                    Ok(()) => (named.resource, named.args),
                    Err(_) => (SCRIPT.to_owned(), named.args),
                },
                Err(_) => return -1,
            }
        }
        _ => return -1,
    };
    let reply = match run(&resource, value, &args) {
        Ok(results) => Value::Array(results),
        Err(error) => {
            tracing::debug!("a call of {resource} into the game was refused: {error}");
            serde_json::json!({ "error": error })
        }
    };
    match serde_json::to_vec(&reply) {
        Ok(bytes) if bytes.len() <= output.len() => {
            output[..bytes.len()].copy_from_slice(&bytes);
            isize::try_from(bytes.len()).unwrap_or(-1)
        }
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_script_s_native_is_checked_like_the_server_s_before_the_game_is_touched() {
        // Outside the frame there is no game to run in; the checks come first all the same.
        let heading = romevi_natives::table()
            .find("SET_ENTITY_HEADING")
            .unwrap()
            .hash;
        for (hash, args, why) in [
            (1, vec![], "no such native"),
            (
                heading,
                vec![json!(0x7FF6_1234_5678u64), json!(1.0)],
                "argument 1",
            ),
            (
                heading,
                vec![json!(null), json!(90.0)],
                "only from the game's frame",
            ),
        ] {
            let error = run("hud", hash, &args).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn the_runtime_gets_json_back_or_the_game_s_reason() {
        let mut output = [0u8; 96];
        let game = |resource: &str, hash: u64, args: &[Value]| {
            if hash == 7 {
                Ok(vec![
                    json!(args.len()),
                    json!({"x": 1.0, "y": 2.0, "z": 3.0}),
                ])
            } else {
                Err(format!("NATIVE: refused for {resource}"))
            }
        };
        let reply = |written: isize, output: &[u8]| {
            serde_json::from_slice::<Value>(&output[..usize::try_from(written).unwrap()]).unwrap()
        };
        let written = answer(
            1,
            7,
            br#"{"resource":"hud","args":[1,"a"]}"#,
            &mut output,
            game,
        );
        assert_eq!(
            reply(written, &output),
            json!([2, {"x": 1.0, "y": 2.0, "z": 3.0}])
        );
        // A refusal comes back with its reason, naming who asked.
        let written = answer(1, 8, br#"{"resource":"hud","args":[]}"#, &mut output, game);
        assert_eq!(
            reply(written, &output),
            json!({"error": "NATIVE: refused for hud"})
        );
        // A name that is no resource's is not used as one.
        let written = answer(
            1,
            8,
            br#"{"resource":"../x y","args":[]}"#,
            &mut output,
            game,
        );
        assert_eq!(
            reply(written, &output),
            json!({"error": "NATIVE: refused for an in-game function"})
        );
        assert_eq!(answer(1, 7, b"not json", &mut output, game), -1);
        assert_eq!(answer(1, 7, b"[]", &mut output, game), -1);
        // Too long for the runtime's buffer, and the operations this game does not offer.
        assert_eq!(
            answer(
                1,
                7,
                br#"{"resource":"hud","args":[]}"#,
                &mut output[..4],
                game
            ),
            -1
        );
        assert_eq!(answer(0, 7, b"[]", &mut output, game), -1);
        // The game's voice, the same way.
        let written = answer(
            VOICE,
            7,
            br#"{"resource":"hud","args":[]}"#,
            &mut output,
            game,
        );
        assert_eq!(
            reply(written, &output),
            json!([0, {"x": 1.0, "y": 2.0, "z": 3.0}])
        );
        assert_eq!(
            answer(3, 7, b"[]", &mut output, game),
            -1,
            "not JSON of a call"
        );
        assert_eq!(answer(5, 7, b"[]", &mut output, game), -1);
        assert_eq!(answer(MAP_PROPS, 7, b"[]", &mut output, game), -1);
        // The map's props, the same way.
        let written = answer(
            MAP_PROPS,
            7,
            br#"{"resource":"hud","args":[1]}"#,
            &mut output,
            game,
        );
        assert_eq!(
            reply(written, &output),
            json!([1, {"x": 1.0, "y": 2.0, "z": 3.0}])
        );
        assert_eq!(answer(4, 0, b"[\"res\"]", &mut output, game), -1);
    }
}
