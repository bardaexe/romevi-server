// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What an RCON connection says: JSON, one object a line, `t` naming its kind.
//!
//! ```text
//! server  {"t":"hello","v":1,"salt":"…","rounds":600000,"nonce":"…"}
//! tool    {"t":"login","nonce":"…","proof":"…","as":"my tool"}
//! server  {"t":"welcome","proof":"…","server":"My server","protocol":"42","seconds":43200}
//! tool    {"t":"run","id":1,"line":"status"}
//! server  {"t":"answer","id":1,"ok":true,"lines":["…"],"closes":false}
//! ```
//!
//! Bytes are standard base64. The key is PBKDF2-HMAC-SHA256 of the password (`salt`, `rounds`, 32
//! bytes); a proof is HMAC-SHA256 under it of `romevi-rcon-1 client` (the server's: `… server`),
//! the tool's nonce, the server's nonce and SHA-256 of the server's certificate.
use crate::{
    console::operate::{Answer, ResourceLine, Status},
    identity::rcon_password::Bytes,
    log::Batch,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

/// The version of what is said here.
pub(super) const VERSION: u32 = 1;

/// The first line of a tool.
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub(super) enum First {
    Login {
        nonce: String,
        proof: String,
        /// What the tool calls itself, for the log.
        #[serde(default, rename = "as")]
        name: String,
    },
}

/// What a tool that signed in asks. Each has a number that its answer carries.
#[derive(Debug, Deserialize)]
pub(super) struct Request {
    #[serde(default)]
    pub(super) id: u64,
    #[serde(flatten)]
    pub(super) wants: Wants,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub(super) enum Wants {
    /// Run a line as the console does.
    Run { line: String },
    /// Every resource and its state.
    Resources,
    /// Start, stop, restart or ensure one resource or `[category]`.
    Resource {
        #[serde(rename = "do")]
        what: Deed,
        name: String,
    },
    /// The server in numbers.
    Status,
    /// Follow the log from line `after` on (none: with the lines kept), or no longer.
    Log {
        on: bool,
        #[serde(default)]
        after: Option<u64>,
    },
    /// The tool is done.
    Bye,
}

/// What is done with a resource.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Deed {
    Start,
    Stop,
    Restart,
    Ensure,
}

impl Deed {
    /// The console's command for it.
    pub(super) fn command(self) -> &'static str {
        match self {
            Deed::Start => "start",
            Deed::Stop => "stop",
            Deed::Restart => "restart",
            Deed::Ensure => "ensure",
        }
    }
}

/// Why a connection is not let in, or ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Why {
    /// The proof is not one of the password's.
    Password,
    /// Too many wrong ones from this address.
    Locked,
    /// Too many connections.
    Busy,
    /// What was said could not be read.
    Form,
    /// The sign-in took too long, or its time is over.
    Late,
}

/// What the server says.
#[derive(Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub(super) enum Says {
    Hello {
        v: u32,
        salt: String,
        rounds: u32,
        nonce: String,
    },
    Welcome {
        proof: String,
        server: String,
        protocol: &'static str,
        /// How long the sign-in lasts at most.
        seconds: u64,
    },
    /// The connection ends. `retry`: the seconds until another try is looked at.
    Refused {
        why: Why,
        #[serde(skip_serializing_if = "Option::is_none")]
        retry: Option<u64>,
    },
    Answer {
        id: u64,
        ok: bool,
        lines: Vec<String>,
        closes: bool,
    },
    Resources {
        id: u64,
        resources: Vec<Resource>,
    },
    Status {
        id: u64,
        name: String,
        players: usize,
        slots: usize,
        protocol: &'static str,
        /// In seconds.
        uptime: u64,
    },
    /// Lines of the log, to who follows it.
    Log {
        missed: u64,
        entries: Vec<Line>,
    },
}

#[derive(Serialize)]
pub(super) struct Resource {
    name: String,
    category: Option<String>,
    state: &'static str,
    why: Option<String>,
    /// Its scripts' time per second, in microseconds.
    script_time: Option<u64>,
}

#[derive(Serialize)]
pub(super) struct Line {
    number: u64,
    /// Milliseconds since 1970.
    at: u64,
    level: &'static str,
    topic: String,
    message: String,
}

impl Says {
    pub(super) fn answer(id: u64, answer: Answer) -> Self {
        Self::Answer {
            id,
            ok: answer.ok,
            lines: answer.lines,
            closes: answer.closes,
        }
    }

    pub(super) fn resources(id: u64, list: Vec<ResourceLine>) -> Self {
        let resource = |line: ResourceLine| Resource {
            name: line.name,
            category: line.category,
            state: line.state,
            why: line.why,
            script_time: line.script_time,
        };
        Self::Resources {
            id,
            resources: list.into_iter().map(resource).collect(),
        }
    }

    pub(super) fn status(id: u64, status: Status) -> Self {
        Self::Status {
            id,
            name: status.name,
            players: status.players,
            slots: status.slots,
            protocol: status.protocol,
            uptime: status.uptime.as_secs(),
        }
    }

    pub(super) fn log(batch: &Batch) -> Self {
        let lines = batch.entries.iter().map(|entry| Line {
            number: entry.number,
            at: entry.at_ms,
            level: entry.level.name(),
            topic: entry.topic.clone(),
            message: entry.message.clone(),
        });
        Self::Log {
            missed: batch.missed,
            entries: lines.collect(),
        }
    }
}

/// Bytes as the messages have them.
pub(super) fn text(bytes: &Bytes) -> String {
    STANDARD.encode(bytes)
}

/// 32 bytes of a message; none when it is anything else.
pub(super) fn bytes(text: &str) -> Option<Bytes> {
    STANDARD.decode(text).ok()?.try_into().ok()
}
