// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A native that faults ends the game, naming whose call it was and what it was given.

use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::sync::Mutex;

use super::execute::FRAMEWORK;

/// Resource names leaked for [`RUNNING`], once each.
static RUNNING_NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

thread_local! {
    /// Whose native runs now on this thread, for [`native_fault`], which runs on the thread
    /// whose call faulted.
    pub(super) static RUNNING: RefCell<&'static str> = const { RefCell::new(FRAMEWORK) };
    /// The call in the game now on this thread, for [`native_fault`]: the native and its wire
    /// arguments, set by [`execute`] around the call only (both live on its frame for that long).
    pub(super) static CALLING: Cell<Option<(*const romevi_natives::Native, *const [Value])>> = const { Cell::new(None) };
}

/// The leaked name of `resource`, the same each time.
pub(super) fn running_name(resource: &str) -> &'static str {
    let mut names = RUNNING_NAMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match names.iter().find(|name| **name == resource) {
        Some(name) => name,
        None => {
            let name: &'static str = Box::leak(resource.to_owned().into_boxed_str());
            names.push(name);
            name
        }
    }
}

/// Whose natives the framework runs now; the framework's own outside [`execute`].
fn running() -> String {
    RUNNING.with(|running| running.borrow().to_string())
}

/// A native faulted (`romevi_game::natives::on_fault`): it may hold the game's native lock, and
/// then no native, the game's own included, could run again and the game would freeze. So the
/// game ends at once, naming the resource, the native and its arguments. The lock is not let go:
/// what the native was doing is half done.
pub(crate) fn native_fault(
    id: Option<u64>,
    fault: romevi_game::guard::Fault,
    held: romevi_game::lock::Held,
) -> ! {
    // SAFETY: `CALLING` is set only by `execute`, around the call this fault ends, whose frame
    // (the native and the arguments) is still on the stack below this one.
    let call = CALLING
        .with(Cell::get)
        .map(|(native, args)| unsafe { described(&*native, &*args) });
    crate::platform::fatal::end(fault_ending(&running(), id, call, fault, held))
}

/// The longest argument list a fault's message shows, in characters.
const CALL_CHARS: usize = 600;
/// The longest string argument shown.
const TEXT_CHARS: usize = 48;
/// Whole numbers past this are shown in hex too.
const SHOWN_IN_HEX: u64 = 0xFFFF;

/// `NAME(name = value, …)`: a native and its wire arguments, for the log. Big numbers are shown
/// in hex too (a 64-bit item, a key).
pub(crate) fn described(native: &romevi_natives::Native, args: &[Value]) -> String {
    let value = |value: &Value| match value {
        Value::Number(number) => match number.as_i64() {
            Some(whole) if whole.unsigned_abs() > SHOWN_IN_HEX => {
                format!("{number} ({:#X})", whole as u64)
            }
            _ => number.to_string(),
        },
        Value::String(text) if text.chars().count() > TEXT_CHARS => {
            format!("{:?}…", text.chars().take(TEXT_CHARS).collect::<String>())
        }
        Value::String(text) => format!("{text:?}"),
        other => other.to_string(),
    };
    let list: Vec<String> = native
        .parameters
        .iter()
        .zip(args)
        .map(|(parameter, arg)| format!("{} = {}", parameter.name, value(arg)))
        .collect();
    let list = list.join(", ");
    let list = if list.chars().count() > CALL_CHARS {
        format!("{}…", list.chars().take(CALL_CHARS).collect::<String>())
    } else {
        list
    };
    format!("{}({list})", native.name)
}

fn fault_ending(
    resource: &str,
    id: Option<u64>,
    call: Option<String>,
    fault: romevi_game::guard::Fault,
    held: romevi_game::lock::Held,
) -> crate::platform::fatal::Ending {
    let native = match id {
        Some(id) => romevi_natives::table()
            .by_hash(id)
            .map_or_else(|| format!("{id:#018X}"), |native| native.name.to_owned()),
        None => "the game's lookup of an entity's script value".to_owned(),
    };
    let call = call.unwrap_or_else(|| format!("{native} (arguments laid out by ROME VI)"));
    let lock = match held {
        romevi_game::lock::Held::Yes => "it still held the game's native lock",
        romevi_game::lock::Held::No => {
            "it had let go of the game's native lock, but what it was doing is left half done"
        }
        romevi_game::lock::Held::Unknown => {
            "whether it still held the game's native lock could not be read"
        }
    };
    crate::platform::fatal::Ending {
        reason: format!(
            "native {call}, run by {resource}, failed in the game with {fault}; {lock}. A native \
             that fails can leave the game's native lock held, and then no native (the game's \
             own too) runs again and the game freezes, so the game ends instead"
        ),
        shown: format!(
            "The game closed: {resource} called the game function {native} with values it could \
             not handle ({fault}). Going on could freeze the game. {} framework.log has the \
             details.",
            if resource == FRAMEWORK {
                "Please send a problem report."
            } else {
                "Tell the server's owner."
            }
        ),
        resource: resource.to_owned(),
        native,
    }
}

/// Why the game did not run `native`, for the server; a fault is logged here too (one reaches
/// here only when no fault handler is set: the handler ends the game first).
pub(crate) fn faulted(
    native: &romevi_natives::Native,
    refused: romevi_game::natives::Refused,
) -> String {
    if let romevi_game::natives::Refused::Faulted(fault, held) = refused {
        tracing::error!(
            "native {} failed with {fault} (lock: {held:?})",
            native.name
        );
    }
    format!("{}: {refused}", native.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_fault_in_a_native_ends_the_game_naming_the_resource_the_native_and_its_arguments() {
        use romevi_game::lock::Held;
        let fault = romevi_game::guard::Fault {
            code: 0xC000_0005,
            at: 0x1_44AA_D563,
        };
        let native = romevi_natives::table()
            .find("_INSERT_OUTFIT_COLLECTION_ITEM")
            .unwrap();
        let item = (0x44E2_1C90u64 << 32) | 0x1234_ABCD;
        let call = described(native, &[json!(3), json!(item as i64)]);
        assert_eq!(
            call,
            format!("_INSERT_OUTFIT_COLLECTION_ITEM(collection = 3, item = {item} ({item:#X}))")
        );
        let ending = fault_ending("wardrobe", Some(native.hash), Some(call), fault, Held::Yes);
        assert_eq!(ending.resource, "wardrobe");
        assert_eq!(ending.native, "_INSERT_OUTFIT_COLLECTION_ITEM");
        assert!(
            ending.reason.starts_with(
                "native _INSERT_OUTFIT_COLLECTION_ITEM(collection = 3, item = 4963"
            ) && ending
                .reason
                .contains("run by wardrobe, failed in the game with an access violation at 0x144aad563; it still held the game's native lock")
                && ending.reason.contains("the game ends instead"),
            "{}",
            ending.reason
        );
        assert!(
            ending.shown.starts_with(
                "The game closed: wardrobe called the game function _INSERT_OUTFIT_COLLECTION_ITEM"
            ) && ending.shown.chars().count() <= 300,
            "{}",
            ending.shown
        );
        // Whatever the lock reads, the game ends; the log says what was read.
        for (held, says) in [
            (Held::No, "had let go"),
            (Held::Unknown, "could not be read"),
        ] {
            let ending = fault_ending("wardrobe", Some(native.hash), None, fault, held);
            assert!(ending.reason.contains(says), "{}", ending.reason);
            assert!(ending.reason.contains("arguments laid out by ROME VI"));
        }
        let ending = fault_ending(FRAMEWORK, None, None, fault, Held::Yes);
        assert_eq!(ending.resource, FRAMEWORK);
        assert!(ending.native.contains("script value"));
        // Whose natives run, outside any call: the framework's; and no call is named.
        assert_eq!(running(), FRAMEWORK);
        assert!(CALLING.with(Cell::get).is_none());
        // Small numbers, negative ones too, are shown as they are.
        let health = romevi_natives::table().find("SET_ENTITY_HEALTH").unwrap();
        let call = described(health, &[Value::Null, json!(-1), json!(0x1_0000)]);
        assert!(
            call.starts_with("SET_ENTITY_HEALTH(entity = null, healthAmount = -1, ")
                && call.contains("= 65536 (0x10000)"),
            "{call}"
        );
        // Long arguments are cut.
        let print = romevi_natives::table().find("PRINTSTRING").unwrap();
        let long = described(print, &[json!("x".repeat(5000))]);
        assert!(long.chars().count() < 80, "{long}");
    }
}
