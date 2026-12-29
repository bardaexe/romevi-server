// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording as a file for speedscope
//! (<https://www.speedscope.app/file-format-schema.json>).

use super::{
    ResourceRecording,
    costs::{FunctionCost, Place, costliest, place},
};
use romevi_pluto::record::Recorded;
use serde::Serialize;
use std::{collections::HashMap, io, time::Duration};

/// The schema speedscope knows the file by.
pub(super) const SCHEMA: &str = "https://www.speedscope.app/file-format-schema.json";

#[derive(Serialize)]
struct File<'a> {
    #[serde(rename = "$schema")]
    schema: &'static str,
    exporter: &'static str,
    name: &'a str,
    shared: Frames,
    profiles: Vec<Profile<'a>>,
    /// Ours: speedscope leaves it alone, and shows no numbers of calls itself.
    functions: Vec<FunctionCost>,
}

#[derive(Serialize)]
struct Frames {
    frames: Vec<Frame>,
}

#[derive(Serialize)]
struct Frame {
    name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    file: String,
    #[serde(skip_serializing_if = "is_none")]
    line: u32,
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde's shape")]
fn is_none(line: &u32) -> bool {
    *line == 0
}

#[derive(Serialize)]
struct Profile<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    name: &'a str,
    unit: &'static str,
    #[serde(rename = "startValue")]
    start: f64,
    #[serde(rename = "endValue")]
    end: f64,
    events: Vec<Step>,
}

/// A function opened (`O`) or closed (`C`) at a time.
#[derive(Serialize)]
struct Step {
    #[serde(rename = "type")]
    kind: char,
    at: f64,
    frame: u32,
}

/// Writes `recordings` as a speedscope file: a profile for each resource, in which every way through
/// the scripts is drawn once, as wide as all its calls together.
pub fn write_speedscope(
    recordings: &[ResourceRecording],
    name: &str,
    out: impl io::Write,
) -> io::Result<()> {
    let mut frames = Vec::new();
    let mut profiles = Vec::new();
    for recording in recordings {
        let first = u32::try_from(frames.len()).map_err(io::Error::other)?;
        frames.extend(recording.recorded.functions.iter().map(|function| {
            let Place { name, file, line } = place(&recording.resource, function);
            let file = if file.is_empty() {
                file
            } else {
                format!("{}/{file}", recording.resource)
            };
            Frame { name, file, line }
        }));
        let (events, end) = steps(&recording.recorded, first);
        profiles.push(Profile {
            kind: "evented",
            name: &recording.resource,
            unit: "microseconds",
            start: 0.0,
            end,
            events,
        });
    }
    let file = File {
        schema: SCHEMA,
        exporter: "ROME VI",
        name,
        shared: Frames { frames },
        profiles,
        functions: costliest(recordings, usize::MAX),
    };
    serde_json::to_writer(out, &file).map_err(io::Error::other)
}

/// A step of the walk through a tree: a place to open, or one to close.
enum Walk {
    Open(u32),
    Close(u32),
}

/// The tree of `recorded` walked from the outside in, each place open for its own time and that of
/// all it called; and where it ends.
fn steps(recorded: &Recorded, first: u32) -> (Vec<Step>, f64) {
    let mut children: HashMap<Option<u32>, Vec<u32>> = HashMap::new();
    for (index, node) in (0u32..).zip(&recorded.nodes) {
        children.entry(node.parent).or_default().push(index);
    }
    let mut events = Vec::with_capacity(recorded.nodes.len() * 2);
    let mut at = Duration::ZERO;
    let mut left: Vec<Walk> = Vec::new();
    let open = |left: &mut Vec<Walk>, parent: Option<u32>| {
        let inside = children.get(&parent).map(Vec::as_slice).unwrap_or_default();
        left.extend(inside.iter().rev().map(|index| Walk::Open(*index)));
    };
    open(&mut left, None);
    while let Some(step) = left.pop() {
        let (kind, index) = match step {
            Walk::Open(index) => ('O', index),
            Walk::Close(index) => ('C', index),
        };
        let node = &recorded.nodes[index as usize];
        events.push(Step {
            kind,
            at: micros(at),
            frame: first + node.function,
        });
        if kind == 'O' {
            at += node.own;
            left.push(Walk::Close(index));
            open(&mut left, Some(index));
        }
    }
    (events, micros(at))
}

fn micros(time: Duration) -> f64 {
    /// Microseconds in a second.
    const EACH_SECOND: f64 = 1e6;
    time.as_secs_f64() * EACH_SECOND
}
