// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The requests sent to the runtime and what it answers.

use romevi_session::packet::{Function, Keys, Page, ToServer};
use serde::{Deserialize, Serialize};

/// One request to the runtime.
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Request<'a> {
    Define {
        resource: &'a str,
        function: &'a Function,
        compatible: bool,
    },
    Forget {
        resource: &'a str,
    },
    Run {
        resource: &'a str,
        task: u64,
        function: &'a str,
        args: &'a [serde_json::Value],
    },
    Send {
        resource: &'a str,
        task: u64,
        data: &'a serde_json::Value,
    },
    Cancel {
        resource: &'a str,
        task: u64,
    },
    Frame {
        milliseconds: u64,
        /// The server's clock as scripts read it; left out before the first view.
        #[serde(skip_serializing_if = "Option::is_none")]
        server_clock: Option<u32>,
        keys: &'a Keys,
    },
    Callback {
        resource: &'a str,
        name: &'a str,
        id: u64,
        body: &'a serde_json::Value,
    },
}

/// A page's call that code in the game took (`Nui.OnCallback` in an in-game function).
#[derive(Clone, Debug, PartialEq)]
pub struct Callback {
    pub resource: String,
    pub name: String,
    pub id: u64,
    pub body: serde_json::Value,
}

/// `print` in an in-game function.
#[derive(Clone, Debug, Deserialize)]
pub struct Log {
    pub resource: String,
    pub message: String,
}

/// What the runtime answered one request with.
#[derive(Debug, Deserialize)]
pub struct Output {
    pub logs: Vec<Log>,
    pub errors: Vec<String>,
    /// For the server: what in-game functions' runs gave back.
    #[serde(default)]
    pub packets: Vec<ToServer>,
    /// For the resources' pages in this game.
    #[serde(default)]
    pub pages: Vec<Page>,
}
