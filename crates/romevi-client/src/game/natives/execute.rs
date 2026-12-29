// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Running one native in the game: checked, laid out in the call memory, called.

use std::sync::LazyLock;

use romevi_game::image::Image;
use romevi_natives::{Call, Failure, Scratch};
use serde_json::Value;

use super::fault::{CALLING, RUNNING, faulted, running_name};
use super::memory::{MEMORY, with_memory};
use super::named::{NativeName, native};

/// The framework's own calls.
pub(crate) const FRAMEWORK: &str = "ROME VI";

/// Why a call did not give results.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// The call is refused, or the native faulted: the reason, naming the native.
    Refused(String),
    /// The game's memory for natives is gone: going on would mean dropping calls.
    Fatal(crate::platform::fatal::Ending),
}

/// Whether the list of the arguments natives read as whole numbers was read from the executable the
/// framework is made for, the only one it attaches to.
fn whole_numbers_known() -> bool {
    static KNOWN: LazyLock<bool> = LazyLock::new(|| {
        let supported = romevi_game::image::SUPPORTED_BLAKE3.map(|byte| format!("{byte:02x}"));
        romevi_natives::plain_numbers_build() == supported.concat()
    });
    *KNOWN
}

pub(super) fn ending(
    resource: &str,
    native: &romevi_natives::Native,
    why: impl std::fmt::Display,
) -> Failed {
    Failed::Fatal(crate::platform::fatal::Ending {
        reason: format!(
            "ROME VI ran out of memory for natives while {resource} ran {}: {why}",
            native.name
        ),
        shown: format!(
            "The game closed: ROME VI ran out of memory for game functions while {resource} \
             ran {}. framework.log has the details.",
            native.name
        ),
        resource: resource.to_owned(),
        native: native.name.to_owned(),
    })
}

/// Lay `args` out for `native` in `scratch`, check the numbers a script gave, hold its pool
/// handles to their pools (`check`), and hand the call to `run` (the game, or a test's
/// stand-in). The scratch is empty again afterwards, whatever happened.
pub(crate) fn execute_in(
    scratch: &mut Scratch,
    resource: &str,
    native: &romevi_natives::Native,
    args: &[Value],
    check: impl FnOnce(&Call) -> Result<(), String>,
    run: impl FnOnce(&mut Call) -> Result<(), String>,
) -> Result<Vec<Value>, Failed> {
    let mut call = match romevi_natives::marshal(native, args, scratch) {
        Ok(call) => call,
        Err(Failure::Refused(why)) => return Err(Failed::Refused(why)),
        Err(Failure::Exhausted(exhausted)) => return Err(ending(resource, native, exhausted)),
    };
    // A resource's numbers are looked at here; the framework's own are hashes and counts it wrote itself.
    let numbers: Vec<(usize, u32)> = match resource {
        FRAMEWORK => Vec::new(),
        _ if whole_numbers_known() => call.numbers().collect(),
        _ => call.every_number().collect(),
    };
    for (index, number) in numbers {
        if let Err(in_use) = romevi_game::memory::check(number) {
            let parameter = &native.parameters[index];
            return Err(Failed::Refused(format!(
                "{}: argument {} (`{} {}`) from {resource} is refused: {in_use}, and a number \
                 given to a native may not be an address",
                native.name,
                index + 1,
                parameter.written,
                parameter.name
            )));
        }
    }
    check(&call).map_err(Failed::Refused)?;
    run(&mut call).map_err(Failed::Refused)?;
    Ok(call.results())
}

/// Who asks for a native. A resource's name comes from the server, so it never decides which
/// rules a call has to keep.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Caller<'a> {
    Framework,
    Resource(&'a str),
}

/// Run `native` for `resource` now: checked, laid out in the call memory, called in the game.
/// If the memory for natives runs out, the game ends here ([`crate::platform::fatal::end`]).
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn execute(
    image: &Image,
    resource: &str,
    native: &romevi_natives::Native,
    args: &[Value],
) -> Result<Vec<Value>, String> {
    // SAFETY: the caller's promise.
    unsafe { execute_for(image, Caller::Resource(resource), native, args) }
}

/// # Safety
/// As [`execute`].
unsafe fn execute_for(
    image: &Image,
    caller: Caller<'_>,
    native: &romevi_natives::Native,
    args: &[Value],
) -> Result<Vec<Value>, String> {
    let resource = match caller {
        Caller::Framework => FRAMEWORK,
        Caller::Resource(name) => name,
    };
    let followed = match caller {
        Caller::Framework => None,
        Caller::Resource(_) => super::given::followed(args),
    };
    let args = followed.as_deref().unwrap_or(args);
    if caller != Caller::Framework && native.own_ped_only() {
        // SAFETY: the caller's promise.
        let own = unsafe { run(image, native!("PLAYER_PED_ID"), &[]) }.ok();
        let own = own.as_ref().and_then(|results| results.first());
        romevi_natives::check_own_ped(native, args, own)?;
    }
    // Leaked once per resource name: few, and kept for the game's life.
    let name = running_name(resource);
    let previous = RUNNING.with(|running| running.replace(name));
    let outcome = with_memory(&MEMORY, native, resource, |memory| {
        // SAFETY: the caller's promise for the thread and scope.
        let check = |call: &Call| unsafe { checked(image, caller, resource, native, args, call) };
        execute_in(&mut memory.scratch, resource, native, args, check, |call| {
            let (cells, count, results) = call.buffers();
            // Named if the native faults (`native_fault`); `native` and `args` outlive the call.
            let outer = CALLING.with(|calling| {
                calling.replace(Some((std::ptr::from_ref(native), std::ptr::from_ref(args))))
            });
            // SAFETY: the caller's promise for the thread and scope. The cells are laid out
            // by `marshal` for this native's parameters, its pointers point into the call's
            // scratch, and the call lives until after the results are read.
            let outcome = unsafe {
                romevi_game::natives::invoke(
                    image,
                    native.hash,
                    native.offset,
                    cells,
                    count,
                    results,
                )
            };
            CALLING.with(|calling| calling.set(outer));
            outcome.map_err(|refused| faulted(native, refused))
        })
    });
    RUNNING.with(|running| *running.borrow_mut() = previous);
    match outcome {
        Ok(results) => {
            if caller != Caller::Framework {
                super::given::note(image, native, &results);
                // SAFETY: the caller's promise.
                unsafe { note(image, resource, native, args) };
            }
            Ok(results)
        }
        Err(Failed::Refused(why)) => Err(why),
        Err(Failed::Fatal(ending)) => crate::platform::fatal::end(ending),
    }
}

/// Whether `call` of `native`, laid out from `args` for `resource`, keeps to what the game has now.
///
/// # Safety
/// As [`execute`].
unsafe fn checked(
    image: &Image,
    caller: Caller<'_>,
    resource: &str,
    native: &romevi_natives::Native,
    args: &[Value],
    call: &Call,
) -> Result<(), String> {
    if caller != Caller::Framework {
        super::given::check(image, native, args)?;
    }
    super::pool_handles::check(image, image.base, resource, native, call)?;
    if caller != Caller::Framework {
        // SAFETY: the caller's promise for the thread and scope.
        let kind = |value| unsafe { super::kind_checks::kind(image, value) };
        romevi_natives::check_entity_kind(resource, native, call, kind)?;
    }
    // SAFETY: the caller's promise for the thread and scope.
    let seats = |value| unsafe { super::seat_checks::seats(image, value) };
    super::seat_checks::check(resource, native, call, seats)?;
    // SAFETY: as above.
    let bones = |value| unsafe { super::window_checks::vehicle_bones(image, value) };
    super::window_checks::check(resource, native, call, bones)
}

/// `resource` ran `native`, and the game took it: its screen fade, its models and what it changed of the
/// player's own person are kept, to take back what it leaves; and the face it animates is its own for a
/// while.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
unsafe fn note(image: &Image, resource: &str, native: &romevi_natives::Native, args: &[Value]) {
    super::fades::note(resource, native, args);
    super::faces::note(native, args);
    super::script_camera::note(native, args);
    crate::game::model_hold::note(resource, native, args);
    // SAFETY: the caller's promise.
    unsafe { super::own_ped::note(image, resource, native, args) };
}

/// Run one of the framework's own natives now, checked like the ones the server sends.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn run(
    image: &Image,
    name: impl NativeName,
    args: &[Value],
) -> Result<Vec<Value>, String> {
    let native = name
        .native()
        .ok_or_else(|| "this game build has no such native".to_owned())?;
    // The framework's own calls are written as a script writes them: arguments left off
    // the end are zero.
    let wire = romevi_natives::prepare(native, args)?;
    // SAFETY: the caller's promise.
    unsafe { execute_for(image, Caller::Framework, native, &wire) }
}

/// Check the game's native lock once, on the thread natives run on, before the first of them
/// (`romevi_game::lock::check`): whether what is read of it after a fault can be believed.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn check_lock(image: &Image) {
    static CHECKED: std::sync::Once = std::sync::Once::new();
    CHECKED.call_once(|| {
        // SAFETY: as above. What it found is logged, and kept for the lock's reading.
        let _ = unsafe { romevi_game::lock::check(image) };
    });
}

#[cfg(test)]
mod tests {
    use super::super::fault::running_name;
    use super::super::memory::{Memory, with_memory};
    use super::*;
    use crate::natives::requests::{Request, SERVER, find};
    use romevi_natives::SCRATCH_BYTES;
    use serde_json::json;
    use std::sync::Mutex;

    /// What `request` comes to, laid out in `scratch` and handed to a stand-in for the game
    /// that notes the cells it was given.
    fn laid_out(
        scratch: &mut Scratch,
        request: &Request,
    ) -> Result<(&'static romevi_natives::Native, Vec<u64>), Failed> {
        let native = find(request).map_err(Failed::Refused)?;
        let mut cells = Vec::new();
        let resource = request.resource.as_deref().unwrap_or(SERVER);
        execute_in(
            scratch,
            resource,
            native,
            &request.args,
            |_| Ok(()),
            |call| {
                cells = call.cells().to_vec();
                Ok(())
            },
        )?;
        Ok((native, cells))
    }

    fn request(name: &str, args: Vec<Value>) -> Request {
        Request {
            id: 1,
            name: name.into(),
            args,
            resource: Some("hud".into()),
        }
    }

    #[test]
    fn what_the_server_asks_is_checked_before_the_game_is_touched() {
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        // By hash, as the server sends it; by name too.
        let (native, cells) = laid_out(
            &mut scratch,
            &request(
                "0xBA3B9AE430D463F9",
                vec![json!("000000000000000A000000000000000B"), json!(90.0)],
            ),
        )
        .unwrap();
        assert_eq!(native.name, "SET_ENTITY_HEADING");
        assert_eq!(cells, [0xB, 0xA, u64::from(90.0f32.to_bits())]);
        assert!(
            laid_out(
                &mut scratch,
                &request("SET_ENTITY_HEADING", vec![json!(null), json!(1.0)])
            )
            .is_ok()
        );

        for (name, args, why) in [
            ("0x0000000000000001", vec![], "no such native"),
            ("0xBA3B9AE430D463F9", vec![json!(null)], "takes 2 arguments"),
            // An address where an entity belongs.
            (
                "0xBA3B9AE430D463F9",
                vec![json!(0x7FF6_1234_5678u64), json!(1.0)],
                "argument 1",
            ),
            ("VI_CRASH_NOW_INT", vec![json!(1)], "refused"),
            (
                "PRINTSTRING",
                vec![json!(0x7FF6_1234_5678u64)],
                "argument 1",
            ),
        ] {
            match laid_out(&mut scratch, &request(name, args)) {
                Err(Failed::Refused(error)) => assert!(error.contains(why), "{name}: {error}"),
                other => panic!("{name}: {other:?}"),
            }
        }
        assert_eq!(scratch.used(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_number_pointing_into_memory_in_use_is_refused_naming_the_resource_and_native() {
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        // Windows maps its shared user data at 0x7FFE0000; the bits above 32 are cut first.
        let shared = 0x7FFE_0010u64;
        let name = "_CREATE_LOCALIZED_TEXT_FROM_LABEL_WITH_ARG";
        let asked_with = |number: u64| vec![json!(7), json!(0), json!(number)];
        for number in [shared, shared | 0x7FF6_0000_0000_0000] {
            match laid_out(&mut scratch, &request(name, asked_with(number))) {
                Err(Failed::Refused(error)) => {
                    assert!(
                        error.starts_with(&format!("{name}: argument 3 (`Any argument`) from hud"))
                            && error.contains("0x7ffe0010 points into memory in use"),
                        "{error}"
                    );
                }
                other => panic!("{other:?}"),
            }
        }
        // The framework's own number is taken as it is.
        let own = Request {
            resource: Some(FRAMEWORK.into()),
            ..request(name, asked_with(shared))
        };
        assert!(laid_out(&mut scratch, &own).is_ok());
        assert!(laid_out(&mut scratch, &request(name, asked_with(250))).is_ok());
        // A health is read as a whole number, whatever a script gives, in the supported game.
        assert!(whole_numbers_known());
        let health = vec![
            json!(null),
            json!(shared),
            json!(null),
            json!(false),
            json!(false),
        ];
        assert!(laid_out(&mut scratch, &request("SET_ENTITY_HEALTH", health)).is_ok());
        assert_eq!(scratch.used(), 0);
    }

    #[test]
    fn running_out_of_native_memory_ends_the_game_and_names_who_asked() {
        // A scratch far too small, as a bug in ROME VI would leave it.
        let mut scratch = Scratch::heap(64);
        let asked = request("PRINTSTRING", vec![json!("hello")]);
        match laid_out(&mut scratch, &asked) {
            Err(Failed::Fatal(ending)) => {
                assert_eq!(
                    (ending.resource.as_str(), ending.native.as_str()),
                    ("hud", "PRINTSTRING")
                );
                assert!(
                    ending.reason.starts_with(
                        "ROME VI ran out of memory for natives while hud ran PRINTSTRING"
                    ),
                    "{}",
                    ending.reason
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(scratch.used(), 0);
    }

    #[test]
    fn calls_on_the_game_s_own_arena_leave_it_as_they_found_it() {
        // The arena the game uses, before its guard page, laid over by the scratch.
        let arena = romevi_game::memory::Arena::new(SCRATCH_BYTES).unwrap();
        // SAFETY: the arena is page-aligned, writable for its size and used by nothing else;
        // the scratch is dropped first.
        let mut scratch = unsafe { Scratch::over(arena.base(), arena.size()) };
        let text = "x".repeat(romevi_natives::MAX_TEXT);
        let calls = [
            request("PRINTSTRING", vec![json!(text)]),
            request(
                "GET_MODEL_DIMENSIONS",
                vec![json!(7), json!({"out": "vector3"}), json!({"out": 32})],
            ),
            request(
                "SET_ENTITY_HEALTH",
                vec![
                    json!(null),
                    json!(-1),
                    json!(null),
                    json!(false),
                    json!(false),
                ],
            ),
            // A struct with a class block of the call's own, and a GUID.
            request(
                "_CREATE_SCRIPT_AREA",
                vec![
                    json!(1),
                    json!({"struct": {"size": 0x70, "class": 0xD6B1_6E1Eu32,
                        "set": [[8, "vector3", {"x": 1.0, "y": 2.0, "z": 3.0}]]}}),
                    json!(0),
                ],
            ),
            request(
                "SET_AMMO_IN_CLIP",
                vec![
                    json!(null),
                    json!({"guid": "000000000000000A000000000000000B"}),
                    json!(12),
                ],
            ),
        ];
        let mut peak = 0;
        for round in 0..100_000 {
            let (_, cells) = laid_out(&mut scratch, &calls[round % calls.len()]).unwrap();
            assert!(!cells.is_empty());
            assert_eq!(scratch.used(), 0);
            if round == calls.len() {
                peak = scratch.peak();
            }
        }
        assert_eq!(scratch.peak(), peak);
        assert!(peak <= arena.size());
        drop(scratch);
    }

    #[test]
    fn every_thread_that_ticks_lays_calls_out_in_the_one_arena_and_none_nests() {
        // The game ticks the framework on whichever worker thread is free: the calls of two
        // frames on two threads share the memory made for the first.
        let memory: Mutex<Option<Memory>> = Mutex::new(None);
        let native = romevi_natives::table().find("PRINTSTRING").unwrap();
        let base = |memory: &Mutex<Option<Memory>>| {
            with_memory(memory, native, "hud", |memory| {
                let asked = request("PRINTSTRING", vec![json!("hello")]);
                execute_in(
                    &mut memory.scratch,
                    "hud",
                    native,
                    &asked.args,
                    |_| Ok(()),
                    |_| Ok(()),
                )?;
                Ok(memory._arena.base().as_ptr() as usize)
            })
            .unwrap()
        };
        let first = std::thread::scope(|scope| scope.spawn(|| base(&memory)).join().unwrap());
        let second = std::thread::scope(|scope| scope.spawn(|| base(&memory)).join().unwrap());
        assert_eq!(first, second);
        assert_eq!(base(&memory), first);
        // A call inside a call (on the thread holding the memory) is refused, not waited for.
        let inner = with_memory(&memory, native, "hud", |_| {
            Ok(with_memory(&memory, native, "hud", |_| Ok(())))
        })
        .unwrap();
        match inner {
            Err(Failed::Refused(why)) => {
                assert!(why.contains("cannot run inside another"), "{why}")
            }
            other => panic!("{other:?}"),
        }
        // The same name, whichever thread asks.
        let name = running_name("hud");
        let elsewhere = std::thread::spawn(|| running_name("hud")).join().unwrap();
        assert!(std::ptr::eq(name, elsewhere));
    }

    #[test]
    fn the_framework_s_own_natives_are_where_the_table_says() {
        // The 105 the framework calls by index were recovered from the previous client; the
        // table was built from other people's study of the same build. They agree.
        for (index, native) in romevi_game::natives::CATALOG.iter().enumerate() {
            let listed = romevi_natives::table()
                .by_hash(native.id)
                .unwrap_or_else(|| panic!("native {index} is not in the table"));
            assert_eq!(
                listed.offset, native.offset,
                "native {index} ({})",
                listed.name
            );
        }
    }
}
