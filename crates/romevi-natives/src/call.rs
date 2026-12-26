// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A native's arguments laid out for its handler, and what it gave back.

use super::buffers::{Buffer, Wanted};
use super::fill;
use super::kinds::{Kind, Native, Parameter, Pointee};
use super::layout::{CLASS_BYTES, OUT_BYTES};
use super::prepare::{MAX_TEXT, POINTER_TAKES, guid, mistake, model, out, vector, whole};
use super::scratch::{ALIGN, Exhausted, Scratch};
use super::script_string;
use serde_json::{Value, json};
use std::ptr::NonNull;

/// Result cells a call has room for.
pub const RESULT_CELLS: usize = 16;
/// Argument cells a call has: more than any native of this build takes. A native that reads
/// past its own arguments reads zeros.
pub const CALL_CELLS: usize = 64;
/// Buffers one call can have: more than any native has pointer parameters.
pub(super) const MAX_OUTS: usize = 8;
/// The bytes of one cell: a 64-bit word.
pub(super) const CELL_BYTES: usize = size_of::<u64>();

/// Why a call could not be laid out.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// What was given is not what the native takes; the message names the native.
    #[error("{0}")]
    Refused(String),
    /// The call's memory ran out. Never expected ([`SCRATCH_BYTES`](crate::SCRATCH_BYTES) fits every native); the
    /// game ends on it rather than drop calls.
    #[error("{0}")]
    Exhausted(#[from] Exhausted),
}

impl From<String> for Failure {
    fn from(refusal: String) -> Self {
        Self::Refused(refusal)
    }
}

impl Native {
    /// The most scratch memory a call of this native can take: the cells, every parameter
    /// that can be a string a string at its longest, every pointer a buffer at its placement
    /// (with room to place it) and its class block.
    pub fn scratch_bytes(&self) -> usize {
        let block = |bytes: usize| bytes.max(1).next_multiple_of(ALIGN);
        let text = block(MAX_TEXT + 1);
        block((CALL_CELLS + RESULT_CELLS) * CELL_BYTES)
            + self
                .parameters
                .iter()
                .map(|parameter| match parameter.kind {
                    Kind::Text => text,
                    Kind::ScriptString => block(script_string::bytes(MAX_TEXT)),
                    Kind::Pointer(_) => match &parameter.layout {
                        None => block(OUT_BYTES),
                        Some(layout) => {
                            let placing = if layout.at == 0 { 0 } else { ALIGN };
                            let class = if layout.class.is_some() {
                                block(CLASS_BYTES)
                            } else {
                                0
                            };
                            block(OUT_BYTES) + placing + class
                        }
                    },
                    Kind::Int if parameter.written == "Any" => text,
                    _ => 0,
                })
                .sum::<usize>()
    }
}

/// A native's arguments laid out for its handler, with the memory its pointers point into, all
/// in the call's [`Scratch`]. Dropping the call gives that memory back, wiped.
pub struct Call<'a> {
    pub(super) native: &'a Native,
    pub(super) scratch: &'a mut Scratch,
    /// [`CALL_CELLS`] argument cells, then [`RESULT_CELLS`] result cells.
    pub(super) args: NonNull<u64>,
    pub(super) results: NonNull<u64>,
    /// The argument cells filled.
    pub(super) count: usize,
    /// A bit per argument cell that holds a number a script gave, and of those the ones the handler
    /// reads as whole numbers and nothing else ([`crate::plain`]).
    pub(super) numbers: u64,
    pub(super) plain: u64,
    /// The buffers the native writes into, and what was asked of each, in parameter order.
    pub(super) outs: [Option<Buffer>; MAX_OUTS],
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        self.scratch.reset();
    }
}

fn float(value: f32) -> u64 {
    u64::from(value.to_bits())
}

fn as_float(cell: u64) -> f64 {
    f64::from(f32::from_bits(cell as u32))
}

impl Call<'_> {
    fn push(&mut self, cell: u64) {
        assert!(self.count < CALL_CELLS, "a native's cells fit a call");
        // SAFETY: `args` is `CALL_CELLS` cells of the scratch, and `count` is below that.
        unsafe { self.args.add(self.count).write(cell) };
        self.count += 1;
    }

    /// A number a script gave: 32 bits of it, marked for [`Call::numbers`].
    fn push_number(&mut self, number: u32) {
        self.numbers |= 1 << self.count;
        self.push(u64::from(number));
    }

    /// A copy of `text`, NUL-terminated, in the scratch: its address.
    fn text(&mut self, text: &str) -> Result<u64, Failure> {
        let block = self.scratch.take(text.len() + 1)?;
        // SAFETY: the block is `len + 1` zeroed bytes of the scratch; the NUL is already there.
        unsafe {
            block
                .as_ptr()
                .copy_from_nonoverlapping(text.as_ptr(), text.len())
        };
        Ok(block.as_ptr() as u64)
    }

    /// `text` as the game's script string object ([`script_string`]), in the scratch: its
    /// address.
    fn script_string(&mut self, text: &str) -> Result<u64, Failure> {
        let bytes = script_string::bytes(text.len());
        let block = self.scratch.take(bytes)?;
        // SAFETY: the block is `bytes` zeroed bytes of the scratch, held by the call.
        let object = unsafe { std::slice::from_raw_parts_mut(block.as_ptr(), bytes) };
        script_string::write(object, text.as_bytes());
        Ok(block.as_ptr() as u64)
    }

    /// The argument cells, in order.
    pub fn cells(&self) -> &[u64] {
        // SAFETY: the first `count` of the call's argument cells are written.
        unsafe { std::slice::from_raw_parts(self.args.as_ptr(), self.count) }
    }

    /// The numbers a script gave for one-cell `int`, `Any` and handle parameters, as the
    /// native gets them: the parameter's index (from 0) and its 32 bits. Strings and buffers
    /// ROME VI made are not among them; nor are hashes, model keys, entities, and an `int` the
    /// handler reads as a whole number and nothing else ([`Native::reads_plain_number`]).
    pub fn numbers(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        self.numbers_in(self.numbers & !self.plain)
    }

    /// [`Call::numbers`] and the whole numbers with them: for a game the list of those was not read
    /// from ([`crate::plain_numbers_build`]).
    pub fn every_number(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        self.numbers_in(self.numbers)
    }

    /// The numbers of the cells `marked`.
    fn numbers_in(&self, marked: u64) -> impl Iterator<Item = (usize, u32)> + '_ {
        let cells = self.cells();
        let mut cell = 0;
        self.native
            .parameters
            .iter()
            .enumerate()
            .filter_map(move |(index, parameter)| {
                let at = cell;
                cell += parameter.kind.cells();
                (marked & (1 << at) != 0).then(|| (index, cells[at] as u32))
            })
    }

    /// For the handler: all [`CALL_CELLS`] argument cells (those past the native's own are
    /// zero), how many are the native's, and the result cells. Both are aligned to 16 bytes
    /// and live in the scratch until the call is dropped.
    pub fn buffers(&mut self) -> (&mut [u64; CALL_CELLS], usize, &mut [u64; RESULT_CELLS]) {
        // SAFETY: two disjoint, aligned runs of the scratch the call holds for its life.
        unsafe {
            (
                &mut *self.args.as_ptr().cast::<[u64; CALL_CELLS]>(),
                self.count,
                &mut *self.results.as_ptr().cast::<[u64; RESULT_CELLS]>(),
            )
        }
    }
}

/// Lay out wire arguments (see [`prepare`](crate::prepare)) for `native`'s handler, in `scratch`. Nothing is
/// taken on trust: a value of the wrong kind is refused, a number a script gave is cut to the
/// 32 bits of its cell, and no cell is ever an address the server chose.
pub fn marshal<'a>(
    native: &'a Native,
    args: &[Value],
    scratch: &'a mut Scratch,
) -> Result<Call<'a>, Failure> {
    if let Some(refusal) = native.refusal() {
        return Err(refusal.into());
    }
    if args.len() != native.parameters.len() {
        return Err(format!(
            "{} takes {} arguments",
            native.name,
            native.parameters.len()
        )
        .into());
    }
    if native.cells() > CALL_CELLS {
        return Err(format!("{} takes more cells than a call has", native.name).into());
    }
    // A value beyond what a resource may give (slow motion) is refused before anything is laid out.
    super::limits::check(native, args)?;
    let cells = scratch
        .take((CALL_CELLS + RESULT_CELLS) * CELL_BYTES)?
        .cast::<u64>();
    // From here on, an early return drops the call, which gives the scratch back.
    let mut call = Call {
        native,
        scratch,
        args: cells,
        // SAFETY: the block holds `CALL_CELLS + RESULT_CELLS` cells.
        results: unsafe { cells.add(CALL_CELLS) },
        count: 0,
        numbers: 0,
        plain: 0,
        outs: [None; MAX_OUTS],
    };
    for (index, (parameter, value)) in native.parameters.iter().zip(args).enumerate() {
        push_argument(&mut call, native, index, parameter, value)?;
    }
    Ok(call)
}

/// Lays out argument `index` of `native` in the call's cells.
fn push_argument(
    call: &mut Call<'_>,
    native: &Native,
    index: usize,
    parameter: &Parameter,
    value: &Value,
) -> Result<(), Failure> {
    let wrong = || Failure::Refused(mistake(native, index, "another kind of value"));
    match parameter.kind {
        Kind::Int | Kind::Int32 => push_whole(call, native, index, parameter, value)?,
        Kind::Hash64 => call.push(
            match value {
                Value::String(_) if parameter.takes_model() => model(value),
                Value::Number(_) => whole(value),
                _ => None,
            }
            .ok_or_else(wrong)?,
        ),
        Kind::Bool => call.push(u64::from(value.as_bool().ok_or_else(wrong)?)),
        Kind::Float => call.push(float(value.as_f64().ok_or_else(wrong)? as f32)),
        Kind::Hash => call.push(
            value
                .as_u64()
                .and_then(|hash| u32::try_from(hash).ok())
                .map(u64::from)
                .ok_or_else(wrong)?,
        ),
        Kind::Guid => {
            let guid = match value {
                Value::Null | Value::String(_) => guid(value).ok_or_else(wrong)?,
                _ => return Err(wrong()),
            };
            call.push(guid as u64);
            call.push((guid >> 64) as u64);
        }
        Kind::Vector => {
            let [x, y, z] = vector(value).ok_or_else(wrong)?;
            call.push(float(x) | (float(y) << 32));
            call.push(float(z));
        }
        Kind::Text | Kind::ScriptString => {
            let text = value.as_str().ok_or_else(wrong)?;
            let address = text_address(call, wrong, text, parameter.kind)?;
            call.push(address);
        }
        Kind::Pointer(declared) => {
            let address = pointer_address(call, native, index, declared, value)?;
            call.push(address);
        }
    }
    Ok(())
}

/// Lays out argument `index` of `native`, an `int`, an `Any` or a handle: one cell.
fn push_whole(
    call: &mut Call<'_>,
    native: &Native,
    index: usize,
    parameter: &Parameter,
    value: &Value,
) -> Result<(), Failure> {
    let wrong = || Failure::Refused(mistake(native, index, "another kind of value"));
    match value {
        // A pool handle is a whole number only.
        Value::String(text) if parameter.written == "Any" && !native.takes_pool_handle(index) => {
            let address = text_address(call, wrong, text, Kind::Text)?;
            call.push(address);
        }
        Value::Number(number)
            if parameter.written == "Any"
                && whole(value).is_none()
                && !native.takes_pool_handle(index) =>
        {
            let number = number.as_f64().ok_or_else(wrong)?;
            call.push_number((number as f32).to_bits());
        }
        Value::Number(_) => {
            let number = whole(value).ok_or_else(wrong)? as u32;
            if native.reads_plain_number(index) {
                call.plain |= 1 << call.count;
            }
            call.push_number(number);
        }
        _ => return Err(wrong()),
    }
    Ok(())
}

/// The address for pointer argument `index`: a buffer of the call's for a struct, a GUID or
/// `Native.Out`. Never a string ([`POINTER_TAKES`]): no pointer parameter is read as
/// characters.
fn pointer_address(
    call: &mut Call<'_>,
    native: &Native,
    index: usize,
    declared: Pointee,
    value: &Value,
) -> Result<u64, Failure> {
    let wrong = || Failure::Refused(mistake(native, index, "another kind of value"));
    match value {
        Value::String(_) => Err(mistake(native, index, POINTER_TAKES).into()),
        _ => match fill::filled(native, index, value)? {
            Some(filled) => {
                let wanted = match filled.size {
                    0 => Wanted::Guid,
                    size => Wanted::Struct(size),
                };
                call.buffer(index, wanted, Some(&filled))
            }
            None => {
                let wanted = out(value, declared)?.ok_or_else(wrong)?;
                call.buffer(index, Wanted::Out(wanted), None)
            }
        },
    }
}

/// A text argument in the call's scratch, as `kind` takes it: plain characters
/// ([`Kind::Text`]) or the game's script string object ([`Kind::ScriptString`]). Its address.
/// Too long a text, or one with a NUL in it, is `wrong`.
fn text_address(
    call: &mut Call<'_>,
    wrong: impl Fn() -> Failure,
    text: &str,
    kind: Kind,
) -> Result<u64, Failure> {
    if !fits(text) {
        return Err(wrong());
    }
    match kind {
        Kind::ScriptString => call.script_string(text),
        _ => call.text(text),
    }
}

/// Whether a text may be handed to a native: at most [`MAX_TEXT`] bytes, no NUL in it.
fn fits(text: &str) -> bool {
    text.len() <= MAX_TEXT && !text.contains('\0')
}

pub(super) fn read(kind: Kind, cells: &[u64]) -> Value {
    match kind {
        Kind::Int32 => json!(cells[0] as u32 as i32),
        Kind::Hash => json!(cells[0] as u32),
        Kind::Bool => json!(cells[0] != 0),
        Kind::Float => json!(as_float(cells[0])),
        Kind::Guid => match u128::from(cells[0]) | (u128::from(cells[1]) << 64) {
            0 => Value::Null,
            guid => json!(format!("{guid:032X}")),
        },
        Kind::Vector => json!({
            "x": as_float(cells[0]),
            "y": as_float(cells[0] >> 32),
            "z": as_float(cells[1]),
        }),
        // A pointer the game gave back means nothing to the server.
        Kind::Text | Kind::ScriptString | Kind::Pointer(_) => json!(cells[0] != 0),
        Kind::Int | Kind::Hash64 => json!(cells[0] as i64),
    }
}
