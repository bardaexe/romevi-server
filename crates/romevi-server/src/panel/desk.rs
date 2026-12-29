// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders that need only the server's folder: its files, its secrets, its log and its set-up.
//! The running server and its keeper answer them alike, so a server that does not start can be put
//! right from the portal.
use std::{
    fs,
    io::{Seek, SeekFrom, Write},
    path::Path,
    time::Duration,
};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::json;

use super::folder::{Folder, alone, fingerprint};
use super::history::PANEL;
use super::logs::{self, Search};
use super::order::{Order, Outcome, Refusal};
use super::{history, pieces, secrets, template};
use crate::config::Registry;
use crate::config::private;
use crate::log::Level;

/// The longest a reader of the log waits for a new line: shorter than the portal waits.
const LONGEST_WAIT: Duration = Duration::from_secs(20);
/// The largest template's zip taken.
const MAX_ZIP: u64 = 64 * 1024 * 1024;

/// What answers them.
pub struct Desk(Folder);

impl Desk {
    /// For the server whose configuration begins at `config`.
    pub fn of(config: &Path, registry: &'static Registry) -> anyhow::Result<Self> {
        Folder::of(config, registry).map(Self)
    }

    /// The outcome of `order`; none when it needs more than the folder.
    pub fn answer(&self, order: &Order) -> Option<Outcome> {
        Some(match order.kind.as_str() {
            "console.lines" => self.lines(order),
            "console.search" => self.search(order),
            "profiler.read" => self.recording(order),
            "files.list" => self.0.list().map(|files| json!({ "files": files })),
            "files.read" => self.read(order),
            "files.check" => self.check(order),
            "files.write" => self.write(order),
            "files.history" => self.history(order),
            "files.old" => self.old(order),
            "secrets.list" => secrets::list(&self.0),
            "secrets.set" => self.secret(order),
            "setup.look" => template::built_in(&self.0).map(|all| json!({ "templates": all })),
            "setup.upload" => self.upload(order),
            "setup.file" => self.template_file(order),
            "setup.apply" => self.apply(order),
            _ => return None,
        })
    }

    fn lines(&self, order: &Order) -> Outcome {
        let wait = Duration::from_millis(order.args["wait_ms"].as_u64().unwrap_or(0));
        let cursor = order.args["cursor"]
            .as_str()
            .filter(|text| !text.is_empty());
        let batch = logs::follow(self.0.root(), cursor, wait.min(LONGEST_WAIT));
        Ok(json!(batch))
    }

    fn search(&self, order: &Order) -> Outcome {
        let word = |name: &str| {
            let text = order.args[name].as_str().filter(|text| !text.is_empty());
            text.map(str::to_owned)
        };
        let number = |name: &str| {
            order.args[name]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
        };
        let wanted = Search {
            text: word("text").unwrap_or_default(),
            level: word("level").and_then(|name| Level::parse(&name)),
            topic: word("topic"),
            day: word("day"),
            days: number("days"),
            most: number("most").map(|most| most as usize),
        };
        let (lines, more) = logs::search(self.0.root(), &wanted);
        Ok(json!({ "lines": lines, "more": more, "days": logs::days(self.0.root()) }))
    }

    fn recording(&self, order: &Order) -> Outcome {
        pieces::recording(self.0.root(), order.text("name")?, order.number("at")?)
    }

    fn read(&self, order: &Order) -> Outcome {
        let text = self.0.read(order.text("path")?)?;
        Ok(json!({ "seen": fingerprint(&text), "text": text }))
    }

    fn check(&self, order: &Order) -> Outcome {
        let problems = self.0.problems(order.text("path")?, order.text("text")?)?;
        Ok(json!({ "problems": problems }))
    }

    fn write(&self, order: &Order) -> Outcome {
        let (path, text) = (order.text("path")?, order.text("text")?);
        self.0.write(path, text, order.args["seen"].as_str())?;
        info!(
            "setting",
            "{path} was changed from the portal by {}", order.by.name
        );
        Ok(json!({ "seen": fingerprint(text) }))
    }

    fn history(&self, order: &Order) -> Outcome {
        let path = order.text("path")?;
        self.0.place(path)?;
        Ok(json!({ "versions": history::list(self.0.root(), path) }))
    }

    /// A text kept of a file. Going back is writing it again, with the same checks.
    fn old(&self, order: &Order) -> Outcome {
        let path = order.text("path")?;
        self.0.place(path)?;
        let text = history::read(self.0.root(), path, order.number("at")?)?;
        Ok(json!({ "text": text }))
    }

    fn secret(&self, order: &Order) -> Outcome {
        let (table, key) = (order.text("table")?, order.text("key")?);
        let value = order.text("value")?;
        secrets::set(&self.0, &order.by.name, (table, key), value)?;
        Ok(json!({}))
    }

    /// A piece of a template's zip; the last one has it taken apart.
    fn upload(&self, order: &Order) -> Outcome {
        let id = order.text("template")?;
        let bytes = BASE64
            .decode(order.text("data")?)
            .map_err(|_| Refusal::bad("the piece does not read"))?;
        let at = order.number("at")?;
        if at.saturating_add(bytes.len() as u64) > MAX_ZIP {
            return Err(Refusal::bad(format!(
                "a template's zip is at most {} MiB",
                MAX_ZIP / (1024 * 1024)
            )));
        }
        if template::BUILT_IN.iter().any(|(name, _)| *name == id) {
            return Err(Refusal::bad("that name is taken"));
        }
        let folder = template::waiting(self.0.root(), id)?;
        let _alone = alone();
        if at == 0 {
            // One waits at a time: none is left behind for good.
            template::forget_waiting(self.0.root())?;
        }
        private::folder(&self.0.root().join(PANEL))?;
        private::folder(&folder)?;
        let zip = folder.join("template.zip");
        let mut file = private::options()
            .create(true)
            .truncate(at == 0)
            .write(true)
            .open(&zip)?;
        if file.metadata()?.len() != at {
            return Err(Refusal::changed("a piece is missing; send the file again"));
        }
        file.seek(SeekFrom::Start(at))?;
        file.write_all(&bytes)?;
        drop(file);
        if order.args["last"].as_bool() != Some(true) {
            return Ok(json!({}));
        }
        let taken = template::take_apart(&self.0, id, &zip);
        // Its files are out of it, or it was no good.
        let _ = fs::remove_file(&zip);
        Ok(json!({ "template": taken? }))
    }

    fn template_file(&self, order: &Order) -> Outcome {
        let text = template::file(&self.0, order.text("template")?, order.text("path")?)?;
        Ok(json!({ "text": text }))
    }

    fn apply(&self, order: &Order) -> Outcome {
        let choice = serde_json::from_value(order.args.clone())
            .map_err(|_| Refusal::bad("the choice does not read"))?;
        let stay: Vec<String> = template::apply(&self.0, &choice, &order.by.name)?;
        Ok(json!({ "stay": stay, "restart": true }))
    }
}
