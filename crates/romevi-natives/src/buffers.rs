// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The buffers a call hands its native, and what it gave back.

use super::call::{CELL_BYTES, Call, Failure, OUT_CELLS, RESULT_CELLS, read};
use super::kinds::{Kind, Pointee};
use super::prepare::Out;
use serde_json::{Value, json};

impl Call<'_> {
    /// A zeroed buffer for the native to write into: its address.
    pub(super) fn buffer(&mut self, wanted: Out) -> Result<u64, Failure> {
        let block = self.scratch.take(OUT_CELLS * CELL_BYTES)?.cast::<u64>();
        let free = self
            .outs
            .iter_mut()
            .find(|out| out.is_none())
            .ok_or_else(|| format!("{} has more buffers than a call has", self.native.name))?;
        *free = Some((block, wanted));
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
        for (buffer, wanted) in self.outs.iter().flatten() {
            // SAFETY: the buffer is `OUT_CELLS` cells of the scratch, held by the call.
            let buffer = unsafe { std::slice::from_raw_parts(buffer.as_ptr(), OUT_CELLS) };
            let cells = [buffer[0], buffer[1]];
            results.push(match wanted {
                Out::Kind(Pointee::Int | Pointee::Unknown) => read(Kind::Int32, &cells),
                Out::Kind(Pointee::Bool) => read(Kind::Bool, &cells),
                Out::Kind(Pointee::Float) => read(Kind::Float, &cells),
                Out::Kind(Pointee::Guid) => read(Kind::Guid, &cells),
                Out::Kind(Pointee::Vector) => read(Kind::Vector, &cells),
                Out::Cells(count) => {
                    Value::Array(buffer[..*count].iter().map(|c| json!(*c as i64)).collect())
                }
            });
        }
        results
    }
}
