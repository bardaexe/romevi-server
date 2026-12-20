// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pool handles: parameters whose number is a slot of one of the game's pools.
//!
//! Some natives take a handle of a pool as a plain number (a volume, an item set, a prompt, a
//! script instance, an interior, a localized text). The game finds the object by the handle's
//! slot and reads the pool's word for that slot without comparing the slot with the pool's
//! capacity (build 1.0.2.1: 42 lookups, none compares; `docs/design/NATIVES-TRACED.md`, "Pool
//! handles"). A slot past the end reads past the pool, and in the shared pool the game then
//! calls through what it found. So the game's side holds each such parameter to its pool before
//! the call ([`admit`]): the slot must be inside the pool, and for a strict entry the handle must
//! be a live one.
//!
//! The table's eleventh column names the pool per parameter: `name=pool` entries separated by
//! `;`. A pool ending in `!` asks for a live handle; `name+<hex>` is the dword at that offset of
//! a pointer parameter's buffer (a handle inside a struct).

/// How far a handle's slot is shifted up: a handle is `slot << 8 | generation` (the lookups do
/// `shr h, 8`, e.g. `+0x8BC581`).
pub const SLOT_SHIFT: u32 = 8;
/// A handle's generation: its low 7 bits (`shl h, 0x18; xor word; test 0x7f000000`, `+0x8BC594`).
pub const HANDLE_GENERATION: u32 = 0x7F;
/// Where the generation sits in a slot's word: bits 24 to 30 (the same test).
pub const WORD_GENERATION_SHIFT: u32 = 24;

/// One of the game's pools a native's handle is a slot of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pool {
    /// The shared script handle pool: volumes, item sets, prompts, interactions, cover points,
    /// blocking areas, looped particle effects, shape tests and more.
    Handles,
    /// Script instances.
    Instances,
    Interiors,
    /// Localized texts.
    Texts,
}

impl Pool {
    pub const ALL: [Pool; 4] = [Pool::Handles, Pool::Instances, Pool::Interiors, Pool::Texts];

    /// Its name in the table and in messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Handles => "handles",
            Self::Instances => "instances",
            Self::Interiors => "interiors",
            Self::Texts => "texts",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|pool| pool.name() == name)
    }

    /// Whether the pool's lookup takes 0 and -1 as "none" before it reads anything: only the
    /// shared pool's (`+0x8BC570`: `lea eax, [rcx + 1]; cmp eax, 2; jb`).
    pub fn takes_none(self) -> bool {
        self == Self::Handles
    }
}

/// One entry of the column: a parameter's handle and the pool it is a slot of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolHandle {
    /// The parameter's index (0 is the first).
    pub parameter: usize,
    /// For a handle inside a struct: its offset in the parameter's buffer.
    pub offset: Option<usize>,
    pub pool: Pool,
    /// The handle must be a live one: slot in use, generation equal.
    pub live: bool,
}

/// One entry of the column as written, before its parameter is found.
pub(super) struct Written<'a> {
    pub(super) name: &'a str,
    pub(super) offset: Option<usize>,
    pub(super) pool: Pool,
    pub(super) live: bool,
}

/// The column as written, one [`Written`] per entry.
pub(super) fn parse_column(column: &str) -> Result<Vec<Written<'_>>, String> {
    column
        .split(';')
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (target, pool) = entry
                .split_once('=')
                .ok_or_else(|| format!("`{entry}`: parameter=pool"))?;
            let (pool, live) = match pool.strip_suffix('!') {
                Some(pool) => (pool, true),
                None => (pool, false),
            };
            let pool = Pool::named(pool).ok_or_else(|| format!("`{entry}`: no such pool"))?;
            let (name, offset) = match target.split_once('+') {
                Some((name, offset)) => (
                    name,
                    Some(
                        usize::from_str_radix(offset, 16)
                            .map_err(|_| format!("`{entry}`: the offset is hexadecimal"))?,
                    ),
                ),
                None => (target, None),
            };
            if name.is_empty() {
                return Err(format!("`{entry}`: no parameter"));
            }
            Ok(Written {
                name,
                offset,
                pool,
                live,
            })
        })
        .collect()
}

/// Why a number is not a handle of its pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotAHandle {
    #[error("slot {slot} of its {capacity}")]
    PastTheEnd { slot: u32, capacity: u32 },
    #[error("slot {slot} holds no live one of that generation")]
    NotLive { slot: u32 },
}

/// The slot a handle names.
pub fn slot(handle: u32) -> u32 {
    handle >> SLOT_SHIFT
}

/// Whether `handle` may go to the game for `entry`, given the pool's `capacity` and live mask.
/// `word` reads the pool's word for a slot; it is asked only for a strict entry, and only for a
/// slot below the capacity. A value the pool takes as none passes without a look.
pub fn admit(
    handle: u32,
    entry: &PoolHandle,
    capacity: u32,
    live_mask: u32,
    word: impl FnOnce(u32) -> Option<u32>,
) -> Result<(), NotAHandle> {
    if entry.pool.takes_none() && none(handle) {
        return Ok(());
    }
    let slot = slot(handle);
    if slot >= capacity {
        return Err(NotAHandle::PastTheEnd { slot, capacity });
    }
    if !entry.live {
        return Ok(());
    }
    let live = word(slot).is_some_and(|word| {
        word & live_mask == live_mask
            && (word >> WORD_GENERATION_SHIFT) & HANDLE_GENERATION == handle & HANDLE_GENERATION
    });
    if live {
        Ok(())
    } else {
        Err(NotAHandle::NotLive { slot })
    }
}

/// 0 and -1: "none" to a pool that [takes none](Pool::takes_none).
pub fn none(handle: u32) -> bool {
    handle == 0 || handle == u32::MAX
}

impl super::call::Call<'_> {
    /// The pool handles this call hands its native, one per [`PoolHandle`] entry: the parameter's
    /// index, the entry, and the 32 bits the native gets (the cell, or the dword at the entry's
    /// offset of the parameter's buffer, filled as the resource asked, zero where it did not).
    pub fn pool_handles(&self) -> impl Iterator<Item = (usize, &PoolHandle, u32)> + '_ {
        let cells = self.cells();
        self.native.pools.iter().filter_map(move |entry| {
            let value = match entry.offset {
                None => {
                    let at: usize = self.native.parameters[..entry.parameter]
                        .iter()
                        .map(|parameter| parameter.kind.cells())
                        .sum();
                    *cells.get(at)? as u32
                }
                Some(offset) => self.buffer_dword(entry.parameter, offset)?,
            };
            Some((entry.parameter, entry, value))
        })
    }
}

impl super::kinds::Native {
    /// One sentence per pool handle this native takes, for the reference.
    pub fn pool_notes(&self) -> impl Iterator<Item = String> + '_ {
        self.pools.iter().map(|entry| {
            let name = self.parameters[entry.parameter].name;
            let what = match entry.offset {
                None => format!("`{name}`"),
                Some(offset) => format!("The field at {offset:#x} of `{name}`"),
            };
            let handle = if entry.live {
                "a handle the game gave, still in use"
            } else {
                "a handle the game gave"
            };
            format!("{what} takes {handle}: any other number is refused.")
        })
    }
}
