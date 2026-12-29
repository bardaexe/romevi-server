// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' pages: which resource has one, and the list the players' games are offered.

use super::Host;
use crate::resources::catalog::{self, Bundle};
use romevi_session::{
    Error,
    resource::{self},
};
use std::collections::BTreeMap;

impl Host {
    /// Whether `resource` is running with a page over the screen; says so on the console when it
    /// is not.
    pub(super) fn has_page(&self, resource: &str, what: &str) -> bool {
        let has = self.bundles.iter().any(|b| {
            b.info.name == resource && b.ui.as_ref().is_some_and(|ui| ui.index.page.is_some())
        });
        if !has {
            warn!(
                "nui",
                "{resource} called {what}, but has no page: add `ui_page = \"index.html\"` to its manifest"
            );
        }
        has
    }

    /// Hands the running resources' pages to the connections, which serve `BLOB` themselves.
    pub(super) fn publish_pages(&mut self) {
        let active = self.runtime.names();
        let running: Vec<&catalog::Ui> = self
            .bundles
            .iter()
            .filter(|b| active.contains(&b.info.name))
            .filter_map(|b| b.ui.as_ref())
            .collect();
        let hashes = || running.iter().map(|ui| &ui.hash);
        if (self.published.as_ref()).is_some_and(|published| published.iter().eq(hashes())) {
            return;
        }
        let hashes: Vec<String> = hashes().cloned().collect();
        let mut blobs = BTreeMap::new();
        for ui in running {
            blobs.insert(ui.hash.clone(), std::sync::Arc::clone(&ui.encoded));
            for (hash, bytes) in &ui.blobs {
                blobs.insert(hash.clone(), std::sync::Arc::clone(bytes));
            }
        }
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade)
            && let Ok(mut slot) = shared.blobs.write()
        {
            *slot = std::sync::Arc::new(blobs);
        }
        self.published = Some(hashes);
    }

    /// The running resource `name`'s bundle.
    pub(super) fn bundle(&self, name: &str) -> Result<&Bundle, Error> {
        resource::validate_name(name)?;
        if !self.running(name) {
            return Err(Error::Resource);
        }
        self.bundles
            .iter()
            .find(|bundle| bundle.info.name == name)
            .ok_or(Error::Resource)
    }
}
