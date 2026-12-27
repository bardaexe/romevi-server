// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Command lists of the framework's own, submitted between two of the game's. Each is used again,
//! and lets go of what it read, once the graphics card has run it.

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{IUnknown, Interface};

/// The most lists on their way at once; past it a frame goes without.
const MOST: usize = 8;

/// One list, and what it needs until it has run.
struct One {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList7,
    kept: Vec<IUnknown>,
    /// The fence's value once it has run.
    until: u64,
}

pub(super) struct Lists {
    device: ID3D12Device,
    fence: ID3D12Fence,
    value: u64,
    all: Vec<One>,
}

impl Lists {
    pub(super) fn new(device: ID3D12Device) -> windows::core::Result<Self> {
        // SAFETY: plain object creation.
        let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }?;
        Ok(Self {
            device,
            fence,
            value: 0,
            all: Vec::new(),
        })
    }

    pub(super) fn device(&self) -> &ID3D12Device {
        &self.device
    }

    /// Record a list with `record`, which gives what the list reads to its last argument. None
    /// when `record` draws nothing, or when every list is still on its way.
    pub(super) fn record(
        &mut self,
        record: impl FnOnce(&ID3D12GraphicsCommandList7, &dyn Fn(*mut c_void)) -> bool,
    ) -> windows::core::Result<Option<ID3D12CommandList>> {
        let Some(at) = self.free()? else {
            return Ok(None);
        };
        let one = &mut self.all[at];
        let kept = std::cell::RefCell::new(Vec::new());
        // SAFETY: the list and its allocator have run (or never did); what is recorded is the
        // caller's.
        unsafe {
            one.allocator.Reset()?;
            one.list.Reset(&one.allocator, None)?;
            let drawn = record(&one.list, &|object| {
                kept.borrow_mut()
                    .extend(IUnknown::from_raw_borrowed(&object).cloned());
            });
            one.kept = kept.into_inner();
            one.list.Close()?;
            Ok(drawn.then_some(one.list.cast()?))
        }
        .inspect(|list| {
            if list.is_some() {
                self.value += 1;
                self.all[at].until = self.value;
            }
        })
    }

    /// A list that has run, or a new one while there are few.
    fn free(&mut self) -> windows::core::Result<Option<usize>> {
        // SAFETY: our own fence.
        let done = unsafe { self.fence.GetCompletedValue() };
        if let Some(at) = self.all.iter().position(|one| one.until <= done) {
            return Ok(Some(at));
        }
        if self.all.len() >= MOST {
            return Ok(None);
        }
        // SAFETY: plain object creation; a new list is open.
        let (allocator, list) = unsafe {
            let allocator: ID3D12CommandAllocator = self
                .device
                .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList7 = self.device.CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &allocator,
                None,
            )?;
            list.Close()?;
            (allocator, list)
        };
        self.all.push(One {
            allocator,
            list,
            kept: Vec::new(),
            until: 0,
        });
        Ok(Some(self.all.len() - 1))
    }

    /// The list recorded last was submitted to `queue`.
    pub(super) fn submitted(&self, queue: &ID3D12CommandQueue) -> windows::core::Result<()> {
        // SAFETY: a live queue of the same device, and our own fence.
        unsafe { queue.Signal(&self.fence, self.value) }
    }

    /// Whether every list has run; then what they read is let go.
    pub(super) fn rest(&mut self) -> bool {
        // SAFETY: our own fence.
        let done = unsafe { self.fence.GetCompletedValue() };
        if done < self.value {
            return false;
        }
        for one in &mut self.all {
            one.kept.clear();
        }
        true
    }
}
