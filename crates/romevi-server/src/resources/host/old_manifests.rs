// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the console says, once for each resource, of a manifest of the servers up to build 14.
//! It goes with `romevi_script::manifest::old`, which says when.

use crate::resources::catalog::Bundle;
use romevi_script::manifest::old;
use std::collections::BTreeSet;

/// The resources that were told already.
#[derive(Default)]
pub(super) struct Told(BTreeSet<String>);

impl Told {
    /// Warns of each of `bundles` whose manifest is the old one, unless it did before.
    pub(super) fn tell(&mut self, bundles: &[Bundle]) {
        for bundle in bundles {
            if let Some(words) = self.words(bundle) {
                warn!("resource", "{}: {words}", bundle.info.name);
            }
        }
    }

    /// What is said of `bundle` now, if anything.
    fn words(&mut self, bundle: &Bundle) -> Option<String> {
        let is_old = bundle.scripts.files.contains_key(old::FILE);
        (is_old && self.0.insert(bundle.info.name.clone())).then(|| old::advice(&bundle.manifest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{catalog, tests::Fixture};

    #[test]
    fn a_resource_with_the_old_manifest_starts_and_is_told_of_once() {
        let fixture = Fixture::new();
        fixture.resource("new", "scripts = ['server.lua']", "");
        fixture.resource("both", "scripts = ['server.lua']", "");
        for name in ["both", "old"] {
            let folder = fixture.0.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(old::FILE), "script 'server.lua'").unwrap();
            std::fs::write(folder.join("server.lua"), "").unwrap();
        }
        let names = ["new", "both", "old"];
        let host = fixture.host(&names);
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        assert_eq!(host.bundles.len(), names.len());

        let loaded = catalog::load_selected(&fixture.0, &names.map(str::to_owned));
        let mut told = Told::default();
        let mut said = |name: &str| {
            let bundle = loaded.bundles.iter().find(|one| one.info.name == name);
            told.words(bundle.unwrap())
        };
        assert!(
            said("old")
                .unwrap()
                .ends_with("\n\nscripts = [\"server.lua\"]\n")
        );
        assert_eq!(said("old"), None);
        assert_eq!(said("new"), None);
        // The new one counts, and the usual line on a file that is not read is the one warning.
        assert_eq!(said("both"), None);
        let both = loaded.bundles.iter().find(|one| one.info.name == "both");
        assert_eq!(
            both.unwrap().manifest.notes,
            ["manifest.lua is not read: manifest.toml is used; delete manifest.lua"]
        );
        // The server writes into no resource's folder.
        assert!(!fixture.0.join("old/manifest.toml").exists());
    }
}
