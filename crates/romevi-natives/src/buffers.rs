// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The buffers a call hands its native, and what it gave back.
//!
//! Every buffer is [`OUT_BYTES`] zeroed bytes of the call's scratch, placed as the parameter's
//! layout says (on a 16-byte boundary, or 8 past one like a script object), holding what the
//! resource filled ([`Filled`]). Pointer fields are zeroed; where the native reads a class
//! header, a class block of the call's own is made and its address put at offset 0. What comes
//! back never holds an address: the header and the pointer fields read as zeros.

use super::call::{CELL_BYTES, Call, Failure, RESULT_CELLS, read};
use super::fill::{Filled, refuse, returned};
use super::kinds::{Kind, Pointee};
use super::layout::{CLASS_BYTES, CLASS_HASH_AT, CLASS_SIZE_AT, Class, OUT_BYTES};
use super::prepare::Out;
use serde_json::{Value, json};
use std::ptr::NonNull;

/// What a buffer gives back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wanted {
    /// What `{"out": …}` asked for.
    Out(Out),
    /// A struct's bytes, this many.
    Struct(usize),
    /// Nothing: a GUID the native reads.
    Guid,
}

/// One buffer of a call: where it is, what it gives back, whose it is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Buffer {
    at: NonNull<u8>,
    wanted: Wanted,
    /// The parameter's index.
    parameter: usize,
}

impl Call<'_> {
    /// A zeroed buffer for parameter `index`, at its placement, holding `filled`: its address.
    pub(super) fn buffer(
        &mut self,
        index: usize,
        wanted: Wanted,
        filled: Option<&Filled>,
    ) -> Result<u64, Failure> {
        let native = self.native;
        let layout = native.parameters[index].layout.as_ref();
        let block = self
            .scratch
            .take_at(OUT_BYTES, layout.map_or(0, |layout| layout.at))?;
        // SAFETY: the block is `OUT_BYTES` zeroed bytes of the scratch, held by the call.
        let bytes = unsafe { std::slice::from_raw_parts_mut(block.as_ptr(), OUT_BYTES) };
        if let Some(filled) = filled {
            bytes[..filled.bytes.len()].copy_from_slice(&filled.bytes);
        }
        if let Some(layout) = layout {
            for field in &layout.pointers {
                bytes[*field..*field + CELL_BYTES].fill(0);
            }
            if let Some(class) = &layout.class {
                let hash = match class {
                    Class::Size(_) => None,
                    Class::Hashes(_) => {
                        Some(filled.and_then(|filled| filled.class).ok_or_else(|| {
                            refuse(native, index, "takes a Native.Struct with a class")
                        })?)
                    }
                };
                let header = self.class_block(class, hash)?;
                bytes[..CELL_BYTES].copy_from_slice(&header.to_le_bytes());
            }
        }
        let free = self
            .outs
            .iter_mut()
            .find(|out| out.is_none())
            .ok_or_else(|| format!("{} has more buffers than a call has", native.name))?;
        *free = Some(Buffer {
            at: block,
            wanted,
            parameter: index,
        });
        Ok(block.as_ptr() as u64)
    }

    /// A class block of the call's own: zeros, with the size word or the name hash the native
    /// reads. Its address.
    fn class_block(&mut self, class: &Class, hash: Option<u32>) -> Result<u64, Failure> {
        let block = self.scratch.take(CLASS_BYTES)?;
        // SAFETY: the block is `CLASS_BYTES` zeroed bytes of the scratch, held by the call.
        let bytes = unsafe { std::slice::from_raw_parts_mut(block.as_ptr(), CLASS_BYTES) };
        match (class, hash) {
            (Class::Size(size), _) => {
                bytes[CLASS_SIZE_AT..CLASS_SIZE_AT + size_of::<u16>()]
                    .copy_from_slice(&size.to_le_bytes());
            }
            (Class::Hashes(_), Some(hash)) => {
                bytes[CLASS_HASH_AT..CLASS_HASH_AT + size_of::<u32>()]
                    .copy_from_slice(&hash.to_le_bytes());
            }
            (Class::Hashes(_), None) => unreachable!("a hash class is named"),
        }
        Ok(block.as_ptr() as u64)
    }

    /// What the call gave: the native's result (none for `void`; several for a native that
    /// returns more than one vector), then each buffer it wrote into, in parameter order.
    pub fn results(&self) -> Vec<Value> {
        // SAFETY: the call's result cells, aligned and live.
        let cells = unsafe { &*self.results.as_ptr().cast::<[u64; RESULT_CELLS]>() };
        let mut results = Vec::new();
        if let Some(kind) = self.native.result {
            let each = kind.cells();
            if self.native.result_cells == each {
                results.push(read(kind, cells));
            } else {
                // `Vector3/4` is two vectors; `Any[3]` three whole numbers.
                for chunk in cells[..self.native.result_cells].chunks_exact(each) {
                    results.push(read(kind, chunk));
                }
            }
        }
        for buffer in self.outs.iter().flatten() {
            let bytes = self.read_back(buffer);
            let cell = |at: usize| {
                u64::from_le_bytes(
                    bytes[at * CELL_BYTES..(at + 1) * CELL_BYTES]
                        .try_into()
                        .expect("a cell"),
                )
            };
            let cells = [cell(0), cell(1)];
            results.push(match buffer.wanted {
                Wanted::Guid => continue,
                Wanted::Struct(size) => returned(&bytes[..size]),
                Wanted::Out(Out::Kind(Pointee::Int | Pointee::Unknown)) => {
                    read(Kind::Int32, &cells)
                }
                Wanted::Out(Out::Kind(Pointee::Bool)) => read(Kind::Bool, &cells),
                Wanted::Out(Out::Kind(Pointee::Float)) => read(Kind::Float, &cells),
                Wanted::Out(Out::Kind(Pointee::Guid)) => read(Kind::Guid, &cells),
                Wanted::Out(Out::Kind(Pointee::Vector)) => read(Kind::Vector, &cells),
                Wanted::Out(Out::Cells(count)) => {
                    Value::Array((0..count).map(|at| json!(cell(at) as i64)).collect())
                }
            });
        }
        results
    }

    /// The dword at `offset` of parameter `parameter`'s buffer as the native gets it, if the
    /// parameter has a buffer in this call.
    pub(super) fn buffer_dword(&self, parameter: usize, offset: usize) -> Option<u32> {
        let buffer = self
            .outs
            .iter()
            .flatten()
            .find(|buffer| buffer.parameter == parameter)?;
        if offset + size_of::<u32>() > OUT_BYTES {
            return None;
        }
        let mut dword = [0u8; size_of::<u32>()];
        // SAFETY: the buffer is `OUT_BYTES` bytes of the scratch, held by the call, and the
        // dword lies inside it.
        dword.copy_from_slice(unsafe {
            std::slice::from_raw_parts(buffer.at.as_ptr().add(offset), size_of::<u32>())
        });
        Some(u32::from_le_bytes(dword))
    }

    /// A buffer's bytes as they go back: the class header and the pointer fields zeroed.
    fn read_back(&self, buffer: &Buffer) -> [u8; OUT_BYTES] {
        let mut bytes = [0u8; OUT_BYTES];
        // SAFETY: the buffer is `OUT_BYTES` bytes of the scratch, held by the call.
        bytes.copy_from_slice(unsafe { std::slice::from_raw_parts(buffer.at.as_ptr(), OUT_BYTES) });
        if let Some(layout) = &self.native.parameters[buffer.parameter].layout {
            for field in layout.zeroed() {
                bytes[field..field + CELL_BYTES].fill(0);
            }
        }
        bytes
    }
}
