// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource gives a native, held to the rules that do not need the table
//! ([`romevi_natives::given`]), with what was given out in this game.
//!
//! Two things are kept, both empty in an ordinary session: handles a resource may give back as
//! they are, and the objects a native gave a resource. Both keep the newest and have a limit.

use std::collections::VecDeque;
use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_game::memory::{Region, committed};
use romevi_natives::given::{Process, addressable, handles_in, object_in, suspicious};
use serde_json::Value;

/// How many handles, and how many objects' places, are kept.
const KEPT: usize = 1024;
/// How much around an object is taken for it.
const AROUND: u64 = 0x1_0000;

/// The handles of this server's resources: gone when the player goes to another
/// ([`forget_handles`]).
static HANDLES: Mutex<VecDeque<u128>> = Mutex::new(VecDeque::new());
/// The places of the objects natives gave. Kept from server to server: what a resource of one
/// learned, one of the next could use.
static PLACES: Mutex<VecDeque<u64>> = Mutex::new(VecDeque::new());

fn locked<T>(kept: &Mutex<VecDeque<T>>) -> std::sync::MutexGuard<'_, VecDeque<T>> {
    kept.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The player goes to another server: its resources got none of these handles.
pub(crate) fn forget_handles() {
    locked(&HANDLES).clear();
}

/// Whether handles of a server's resources are still kept.
pub(crate) fn keeps_handles() -> bool {
    !locked(&HANDLES).is_empty()
}

/// The newest [`KEPT`] of `kept`, `entry` among them.
///
/// Whether an older one had to go for it.
fn keep<T: PartialEq>(kept: &mut VecDeque<T>, entry: T) -> bool {
    if kept.contains(&entry) {
        return false;
    }
    let full = kept.len() == KEPT;
    if full {
        kept.pop_front();
    }
    kept.push_back(entry);
    full
}

fn holds(region: &Region, address: u64) -> bool {
    address
        .checked_sub(region.base)
        .is_some_and(|offset| offset < region.size)
}

struct Game {
    image: Region,
}

impl Process for Game {
    fn in_use(&self, address: u64) -> bool {
        committed(address).is_some()
    }

    fn in_game(&self, address: u64) -> bool {
        holds(&self.image, address)
            || locked(&PLACES)
                .iter()
                .any(|place| place.abs_diff(address) < AROUND)
    }

    fn gave(&self, handle: u128) -> bool {
        locked(&HANDLES).contains(&handle)
    }
}

/// Refuse what a resource may not give `native`, whatever the table says of it.
pub(super) fn check(
    image: &Image,
    native: &romevi_natives::Native,
    args: &[Value],
) -> Result<(), String> {
    let image = Region {
        base: image.base,
        size: image.size,
        state: romevi_game::memory::State::Committed,
    };
    romevi_natives::given::check(native, args, &Game { image })
}

/// What `native` gave a resource.
pub(super) fn note(image: &Image, native: &romevi_natives::Native, results: &[Value]) {
    if let Some(place) = object_in(native, results) {
        note_object(place, |address| image.read_u64(address));
    }
    handles_in(results).for_each(hand_out);
}

/// Keeps `place` if an object is there: it starts with the place of what describes it.
fn note_object(place: u64, read: impl Fn(u64) -> Option<u64>) {
    let object = read(place).is_some_and(|head| addressable(head) && committed(head).is_some());
    if object
        && !locked(&PLACES)
            .iter()
            .any(|kept| kept.abs_diff(place) < AROUND / 2)
    {
        keep(&mut locked(&PLACES), place);
    }
}

/// A handle a resource gets, from a native or from ROME VI.
pub(crate) fn hand_out(handle: u128) {
    static TOLD: std::sync::Once = std::sync::Once::new();
    if suspicious(handle, |half| committed(half).is_some()) && keep(&mut locked(&HANDLES), handle) {
        // Never expected: such handles are not rare in this session, and an old one a resource
        // still holds is refused.
        TOLD.call_once(|| {
            tracing::warn!("natives: more than {KEPT} handles are kept");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_game::memory::State;
    use romevi_natives::given;
    use serde_json::json;

    fn region(base: u64) -> Region {
        Region {
            base,
            size: 0x1000,
            state: State::Committed,
        }
    }

    #[test]
    fn the_newest_are_kept_once_each() {
        let mut kept = VecDeque::new();
        for n in 0..=KEPT {
            assert_eq!(keep(&mut kept, n), n == KEPT);
            assert!(!keep(&mut kept, n));
        }
        assert_eq!((kept.len(), kept[0], kept[KEPT - 1]), (KEPT, 1, KEPT));
        assert!(holds(&region(0x1000), 0x1000) && holds(&region(0x1000), 0x1FFF));
        assert!(!holds(&region(0x1000), 0xFFF) && !holds(&region(0x1000), 0x2000));
    }

    /// With this process's own memory in place of the game's.
    #[cfg(windows)]
    #[test]
    fn a_key_the_game_cannot_have_is_refused_and_what_was_given_out_is_not() {
        let find = |name: &str| romevi_natives::table().find(name).unwrap();
        let (model, heading) = (find("REQUEST_MODEL"), find("SET_ENTITY_HEADING"));
        let game = Game {
            image: region(0x7FF6_0000_0000),
        };
        let owned = Box::new([0u64; 4]);
        let place = owned.as_ptr() as u64;
        let error = given::check(model, &[json!(place as i64), json!(false)], &game).unwrap_err();
        assert!(error.contains("is no key of the game"), "{error}");
        for name in ["airbus", "adder"] {
            let key = json!(romevi_natives::model_key(name) as i64);
            assert_eq!(given::check(model, &[key, json!(false)], &game), Ok(()));
        }
        // A handle, before and after the game gave it.
        let handle = (0xA1B2_C3D4_E5F6_0718_u128 << 64) | u128::from(place);
        let args = [json!(format!("{handle:032X}")), json!(1.0)];
        assert!(given::check(heading, &args, &game).is_err());
        hand_out(handle);
        assert_eq!(given::check(heading, &args, &game), Ok(()));
        assert!(keeps_handles());
        // The next server's resources got none.
        forget_handles();
        assert!(!keeps_handles());
        assert!(given::check(heading, &args, &game).is_err());
        // Two numbers in a cell are taken, a time a native gave among them.
        let time = find("_COLLECTABLE_SET_TIME_FOUND");
        let now = json!(place as i64);
        assert_eq!(
            given::object_in(find("_GET_POSIX_TIME_MS"), std::slice::from_ref(&now)),
            None
        );
        let args = [json!(1), now];
        assert_eq!(given::check(time, &args, &game), Ok(()));
        // An object a native gave.
        let memory = vec![0u64; 0x8000];
        let object = memory.as_ptr() as u64;
        let flags = |value: u64| {
            let native = find("TASK_FLEE_PED");
            let args = [json!(null), json!(null), json!(1), json!(value as i64)];
            given::check(native, &args, &game)
        };
        assert_eq!(flags(object), Ok(()));
        note_object(object, |_| Some(5));
        assert_eq!(flags(object), Ok(()), "nothing there describes an object");
        note_object(object, |_| Some(place));
        assert!(flags(object).unwrap_err().contains("argument 4"));
        assert!(flags(object + 0x40).is_err());
        assert_eq!(flags(object + 2 * AROUND), Ok(()));
    }
}
