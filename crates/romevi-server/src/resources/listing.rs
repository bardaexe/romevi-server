// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the console lists and completes: the resources and their commands.
use romevi_script::CommandInfo;

/// Resources and their commands, as the resource worker last published them.
#[derive(Clone, Default)]
pub struct Catalog {
    pub resources: Vec<ResourceState>,
    /// Category folders (`[core]`) in the resources folder; `ensure [core]` runs what is inside.
    pub categories: Vec<String>,
    pub commands: Vec<CommandInfo>,
}

#[derive(Clone, Debug)]
pub struct ResourceState {
    pub name: String,
    pub state: State,
    /// An asset from the portal, not a folder.
    pub from_portal: bool,
    /// The category folders it is in (`[core]/[jobs]`), if any.
    pub category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Stopped,
    Failed(String),
}
