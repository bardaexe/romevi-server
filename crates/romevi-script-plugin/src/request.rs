// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the host asks of an instance, and the reply it reads.
use crate::Instance;
use romevi_session::packet::{Function, Keys, Page, ToServer};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The time all in-game functions of one frame may take together.
const FRAME_BUDGET: Duration = Duration::from_millis(2);

/// `print` in an in-game function.
#[derive(Serialize)]
pub(crate) struct Log {
    pub(crate) resource: String,
    pub(crate) message: String,
}

/// What the host asks of an instance.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Request {
    Define {
        resource: String,
        function: Function,
        compatible: bool,
    },
    Forget {
        resource: String,
    },
    Run {
        resource: String,
        task: u64,
        function: String,
        args: Vec<serde_json::Value>,
    },
    Send {
        resource: String,
        task: u64,
        data: serde_json::Value,
    },
    Cancel {
        resource: String,
        task: u64,
    },
    Frame {
        milliseconds: u64,
        /// The server's clock as scripts read it (`Timer.ServerNow`); none before the first view.
        #[serde(default)]
        server_clock: Option<u32>,
        keys: Keys,
    },
    Callback {
        resource: String,
        name: String,
        id: u64,
        body: serde_json::Value,
    },
}

impl Instance {
    /// Hand the request to the runner; it reports problems in its turn.
    pub(crate) fn apply(&mut self, request: Request) {
        let runner = &mut self.runner;
        match request {
            Request::Define {
                resource,
                function,
                compatible,
            } => runner.define(&resource, &function, compatible),
            Request::Forget { resource } => runner.forget(&resource),
            Request::Run {
                resource,
                task,
                function,
                args,
            } => runner.run(&resource, task, &function, args),
            Request::Send {
                resource,
                task,
                data,
            } => runner.send(&resource, task, data),
            Request::Cancel { resource, task } => runner.cancel(&resource, task),
            Request::Frame {
                milliseconds,
                server_clock,
                keys,
            } => {
                runner.server_clock(server_clock);
                runner.frame(Duration::from_millis(milliseconds), keys, FRAME_BUDGET);
            }
            Request::Callback {
                resource,
                name,
                id,
                body,
            } => runner.callback(&resource, &name, id, &body),
        }
    }
}

/// The reply to one request.
#[derive(Serialize)]
pub(crate) struct Output {
    pub(crate) logs: Vec<Log>,
    pub(crate) errors: Vec<String>,
    pub(crate) packets: Vec<ToServer>,
    pub(crate) pages: Vec<Page>,
}
