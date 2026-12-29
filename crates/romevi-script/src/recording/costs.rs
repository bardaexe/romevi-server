// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each function of a recording cost, and how it is named.

use super::ResourceRecording;
use romevi_pluto::record::Function;
use serde::Serialize;
use std::time::Duration;

/// What one function cost in a recording, wherever it was called.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionCost {
    pub resource: String,
    /// As its first caller named it.
    pub function: String,
    /// Its script (`server/main.lua`), `api/<class>` for ROME VI's own, empty for the server's.
    pub file: String,
    /// The line it begins at; 0 when it has none.
    pub line: u32,
    pub calls: u64,
    /// How long it ran itself, without what it called.
    pub own_micros: u64,
}

/// The `most` functions of `recordings` that ran longest themselves, the longest first.
pub fn costliest(recordings: &[ResourceRecording], most: usize) -> Vec<FunctionCost> {
    let mut all: Vec<(Duration, FunctionCost)> = recordings.iter().flat_map(costs).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.function.cmp(&b.1.function)));
    all.into_iter().take(most).map(|(_, cost)| cost).collect()
}

fn costs(recording: &ResourceRecording) -> Vec<(Duration, FunctionCost)> {
    let functions = &recording.recorded.functions;
    let mut sums = vec![(0, Duration::ZERO); functions.len()];
    for node in &recording.recorded.nodes {
        let (calls, own) = &mut sums[node.function as usize];
        *calls += node.calls;
        *own += node.own;
    }
    functions
        .iter()
        .zip(sums)
        .map(|(function, (calls, own))| {
            let place = place(&recording.resource, function);
            let cost = FunctionCost {
                resource: recording.resource.clone(),
                function: place.name,
                file: place.file,
                line: place.line,
                calls,
                own_micros: u64::try_from(own.as_micros()).unwrap_or(u64::MAX),
            };
            (own, cost)
        })
        .collect()
}

/// How a function is shown.
pub(super) struct Place {
    pub(super) name: String,
    pub(super) file: String,
    pub(super) line: u32,
}

/// The name of a function of `resource`, its file without the resource's name, and its line.
pub(super) fn place(resource: &str, function: &Function) -> Place {
    let source = function.source.as_str();
    let own = source.strip_prefix('@').map(|path| {
        path.strip_prefix(resource)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(path)
    });
    let native = source == "=[C]";
    let file = match own {
        Some(path) => path,
        None if native => "",
        None => source.trim_start_matches('='),
    };
    let line = u32::try_from(function.line).unwrap_or(0);
    let name = if line == 0 && !native {
        // A script's top level.
        file.to_owned()
    } else if function.name.is_empty() {
        "(function)".to_owned()
    } else {
        function.name.clone()
    };
    Place {
        name,
        file: file.to_owned(),
        line,
    }
}
