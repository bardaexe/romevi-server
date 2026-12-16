// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources folder as an index: each resource folder by name, and each category with the
//! resources inside it.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use crate::config::is_category;

/// How deep categories may nest (`[a]/[b]/...`).
pub(super) const CATEGORY_DEPTH: usize = 8;

/// What the resources folder holds: each resource folder by name, and each category with the
/// resources inside it. Read again every time resources load, so new folders are found.
#[derive(Default)]
pub(in crate::resources) struct Index {
    /// Resource folders by name, relative to the resources folder. More than one: the name is
    /// taken twice, and neither can load until one is renamed.
    pub resources: BTreeMap<String, Vec<PathBuf>>,
    /// Categories (`[core]`) and the resources inside them, nested ones included, in the order
    /// of their paths. Two categories of the same name (`[a]/[misc]`, `[b]/[misc]`) are one.
    pub categories: BTreeMap<String, Vec<String>>,
}

impl Index {
    pub fn scan(root: &Path) -> Self {
        let mut index = Self::default();
        if let Ok(canonical) = root.canonicalize() {
            index.walk(&canonical, &canonical, Path::new(""), &mut Vec::new());
        }
        index
    }

    pub(super) fn walk(
        &mut self,
        root: &Path,
        folder: &Path,
        relative: &Path,
        parents: &mut Vec<String>,
    ) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        let mut entries: Vec<_> = entries
            .flatten()
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
            .filter(|(name, path)| !name.starts_with('.') && path.is_dir())
            .collect();
        entries.sort();
        for (name, path) in entries {
            let inside = relative.join(&name);
            if is_category(&name) {
                // A category that leads outside the resources folder (a link) is not followed.
                if parents.len() >= CATEGORY_DEPTH
                    || !path.canonicalize().is_ok_and(|p| p.starts_with(root))
                {
                    continue;
                }
                self.categories.entry(name.clone()).or_default();
                parents.push(name);
                self.walk(root, &path, &inside, parents);
                parents.pop();
            } else {
                for category in parents.iter() {
                    let members = self.categories.entry(category.clone()).or_default();
                    if !members.contains(&name) {
                        members.push(name.clone());
                    }
                }
                self.resources.entry(name).or_default().push(inside);
            }
        }
    }

    /// The resources inside `category`, nested categories included.
    pub fn members(&self, category: &str) -> Option<&[String]> {
        self.categories.get(category).map(Vec::as_slice)
    }

    /// Names taken by more than one folder, with the folders.
    pub fn duplicates(&self) -> impl Iterator<Item = (&String, &Vec<PathBuf>)> {
        self.resources
            .iter()
            .filter(|(_, folders)| folders.len() > 1)
    }
}
