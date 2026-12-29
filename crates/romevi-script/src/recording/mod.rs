// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of the functions scripts run: what each resource's state recorded
//! (`romevi_pluto::record`), as a list of its costliest functions and as a file for speedscope
//! (<https://www.speedscope.app/file-format-schema.json>).

mod costs;
mod files;
mod speedscope;

pub use costs::{FunctionCost, costliest};
pub use files::write;
pub use speedscope::write_speedscope;

use romevi_pluto::record::{Limits, Recorded};

/// The most different functions recorded of one resource.
const FUNCTIONS: usize = 4096;
/// The most places in one resource's tree of calls, and in all resources' trees together. A place
/// takes about 150 bytes of the file.
const NODES_EACH: usize = 20_000;
pub(crate) const NODES_TOGETHER: usize = 200_000;
/// How deep calls are followed.
const DEPTH: usize = 128;

/// The limits of a recording of `resources` resources at once.
pub(crate) fn limits(resources: usize) -> Limits {
    Limits {
        functions: FUNCTIONS,
        nodes: NODES_EACH.min(NODES_TOGETHER / resources.max(1)),
        depth: DEPTH,
    }
}

/// What was recorded of one resource.
#[derive(Clone, Debug)]
pub struct ResourceRecording {
    pub resource: String,
    pub(crate) recorded: Recorded,
}

impl crate::Runtime {
    /// Records the functions of `resource`, or of every one that runs, from now on. False when it does
    /// not run. A recording under way starts again.
    pub fn record_start(&self, resource: Option<&str>) -> bool {
        let of: Vec<_> = self
            .resources
            .iter()
            .filter(|(name, _)| resource.is_none_or(|wanted| wanted == *name))
            .collect();
        let limits = limits(of.len());
        for (_, resource) in &of {
            resource.vm.recorder().start(limits);
        }
        !of.is_empty()
    }

    /// Ends the recording: what each resource recorded, by name. A resource that stopped meanwhile
    /// took its part with it.
    pub fn record_stop(&self) -> Vec<ResourceRecording> {
        self.resources
            .iter()
            .filter_map(|(name, resource)| {
                Some(ResourceRecording {
                    resource: name.clone(),
                    recorded: resource.vm.recorder().stop()?,
                })
            })
            .collect()
    }
}

impl ResourceRecording {
    /// Whether the scripts called more than is kept: some calls are counted at their caller.
    pub fn cut(&self) -> bool {
        self.recorded.cut
    }
}

#[cfg(test)]
mod tests;
