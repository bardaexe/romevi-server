// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The lines typed on the console, kept in its history file: all but those that give a secret its
//! value (`set api_key ...`).
use super::exec::holds_secret;
use crate::app::Hub;
use reedline::{
    FileBackedHistory, History, HistoryItem, HistoryItemId, HistorySessionId, Result, SearchQuery,
};
use std::{path::PathBuf, sync::Weak};

/// The lines kept in the file.
const LINES: usize = 1000;

/// The history file, for the console of one server.
pub(super) struct Typed {
    file: FileBackedHistory,
    shared: Weak<Hub>,
}

impl Typed {
    pub(super) fn at(path: PathBuf, shared: Weak<Hub>) -> Result<Self> {
        let file = FileBackedHistory::with_file(LINES, path)?;
        Ok(Self { file, shared })
    }
}

impl History for Typed {
    /// Without an id for a line that is not kept, as for an empty one.
    fn save(&mut self, item: HistoryItem) -> Result<HistoryItem> {
        let shared = self.shared.upgrade();
        if shared.is_some_and(|shared| holds_secret(&shared, &item.command_line)) {
            return Ok(HistoryItem { id: None, ..item });
        }
        self.file.save(item)
    }

    fn load(&self, id: HistoryItemId) -> Result<HistoryItem> {
        self.file.load(id)
    }

    fn count(&self, query: SearchQuery) -> Result<i64> {
        self.file.count(query)
    }

    fn search(&self, query: SearchQuery) -> Result<Vec<HistoryItem>> {
        self.file.search(query)
    }

    fn update(
        &mut self,
        id: HistoryItemId,
        updater: &dyn Fn(HistoryItem) -> HistoryItem,
    ) -> Result<()> {
        self.file.update(id, updater)
    }

    fn clear(&mut self) -> Result<()> {
        self.file.clear()
    }

    fn delete(&mut self, id: HistoryItemId) -> Result<()> {
        self.file.delete(id)
    }

    fn sync(&mut self) -> std::io::Result<()> {
        self.file.sync()
    }

    fn session(&self) -> Option<HistorySessionId> {
        self.file.session()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_line_with_a_secret_is_never_in_the_file() {
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let name = format!("romevi-history-{}.txt", crate::identity::token::issue());
        let path = std::env::temp_dir().join(name);
        let mut history = Typed::at(path.clone(), Arc::downgrade(&server.shared)).unwrap();
        for line in [
            "status",
            "set api_key hunter2",
            "/setr db_password hunter2",
            "rcon_password hunter2",
            "set greeting hello",
        ] {
            history.save(HistoryItem::from_command_line(line)).unwrap();
        }
        history.sync().unwrap();
        let kept = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            kept.lines().collect::<Vec<_>>(),
            ["status", "set greeting hello"]
        );
        drop(history);
        std::fs::remove_file(&path).unwrap();
    }
}
