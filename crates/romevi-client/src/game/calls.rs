// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `Game` facade: the framework's own calls to the game, by name, for one frame.

use std::sync::Mutex;

use romevi_game::image::Image;
use serde_json::Value;

use crate::game::natives::{NativeName, faulted, native, run};

/// The framework's own calls, by name, for one frame: what the features use to read and change
/// the game. A native that fails is logged once (by name) and reads as nothing.
pub(crate) struct Game<'a> {
    image: &'a Image,
}

/// Natives that failed already, so each is logged once.
static FAILED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn failed(name: &'static str, error: &str) {
    if let Ok(mut failed) = FAILED.lock()
        && !failed.contains(&name)
    {
        failed.push(name);
        tracing::warn!("{name} failed in this game: {error}");
    }
}

impl<'a> Game<'a> {
    /// # Safety
    /// Use it only inside the framework's script scope (from `Owner::tick`), in the
    /// framework's tick, and drop it before the scope ends.
    pub(crate) unsafe fn new(image: &'a Image) -> Self {
        Self { image }
    }

    pub(crate) fn image(&self) -> &'a Image {
        self.image
    }

    /// Run `name` with `args`; its results, or none when it failed.
    pub(crate) fn call(&self, name: impl NativeName, args: &[Value]) -> Option<Vec<Value>> {
        // SAFETY: `new`'s promise.
        match unsafe { run(self.image, name, args) } {
            Ok(results) => Some(results),
            Err(error) => {
                failed(name.name(), &error);
                None
            }
        }
    }

    /// Run a native that gives nothing back; whether it ran.
    pub(crate) fn run(&self, name: impl NativeName, args: &[Value]) -> bool {
        self.call(name, args).is_some()
    }

    fn first(&self, name: impl NativeName, args: &[Value]) -> Option<Value> {
        self.call(name, args)?.into_iter().next()
    }

    pub(crate) fn bool(&self, name: impl NativeName, args: &[Value]) -> bool {
        self.first(name, args).and_then(|v| v.as_bool()) == Some(true)
    }

    pub(crate) fn int(&self, name: impl NativeName, args: &[Value]) -> Option<i64> {
        self.first(name, args)?.as_i64()
    }

    pub(crate) fn float(&self, name: impl NativeName, args: &[Value]) -> Option<f32> {
        let value = self.first(name, args)?.as_f64()? as f32;
        value.is_finite().then_some(value)
    }

    pub(crate) fn vector(&self, name: impl NativeName, args: &[Value]) -> Option<[f32; 3]> {
        vector(&self.first(name, args)?)
    }

    /// An entity a native gives (none for `null`).
    pub(crate) fn entity(&self, name: impl NativeName, args: &[Value]) -> Option<Value> {
        self.first(name, args).filter(Value::is_string)
    }

    /// Whether `entity` (as natives take it) names a live entity: through the game's own lookup,
    /// with no native. Check an entity the framework kept from an earlier frame before giving
    /// it to a native.
    pub(crate) fn valid(&self, entity: u128) -> bool {
        // SAFETY: `new`'s promise for the thread and scope.
        entity != 0 && unsafe { romevi_game::hooks::entity_address(self.image, entity) }.is_some()
    }

    /// The local player's ped.
    pub(crate) fn ped(&self) -> Option<Value> {
        self.entity(native!("PLAYER_PED_ID"), &[])
    }

    /// Run `name` with cells laid out by the caller: for the natives whose pointer parameter
    /// must hold a value (`DELETE_ENTITY` takes the entity to delete by its address).
    ///
    /// # Safety
    /// Every cell that is an address must point at memory that lives through the call and is
    /// large enough for what the native reads or writes there.
    pub(crate) unsafe fn raw(
        &self,
        name: impl NativeName,
        cells: &[u64],
    ) -> Option<[u64; romevi_game::natives::RESULT_CELLS]> {
        let native = name.native()?;
        // SAFETY: `new`'s promise for the thread and scope; the caller's for the cells.
        match unsafe {
            romevi_game::natives::invoke_cells(self.image, native.hash, native.offset, cells)
        } {
            Ok(cells) => Some(cells),
            Err(refused) => {
                failed(name.name(), &faulted(native, refused));
                None
            }
        }
    }

    /// Delete an entity the framework made (`DELETE_ENTITY`, which takes it by address).
    pub(crate) fn delete(&self, entity: u128) {
        // One gone already is not given to the native.
        if !self.valid(entity) {
            return;
        }
        #[repr(C, align(16))]
        struct Cell(u128);
        let mut cell = Cell(entity);
        // SAFETY: the one pointer is to `cell`, sixteen aligned bytes of the framework's own
        // (not a script's number) that live through the call.
        unsafe { self.raw(native!("DELETE_ENTITY"), &[(&raw mut cell) as u64]) };
    }
}

/// A `Vector3` a native gave.
pub(crate) fn vector(value: &Value) -> Option<[f32; 3]> {
    let part = |name: &str| value.get(name)?.as_f64().map(|v| v as f32);
    let vector = [part("x")?, part("y")?, part("z")?];
    vector.iter().all(|v| v.is_finite()).then_some(vector)
}

/// An entity as natives take it, from its two cells.
pub(crate) fn entity(guid: u128) -> Value {
    Value::String(format!("{guid:032X}"))
}
