// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A package looked through file by file, the packages inside it too, and what that adds up to.

use super::look::{self, Look};
use super::{Budget, Entry, Refusal, Verdict, names, zip};

/// How deep a package inside a package is opened; deeper counts as not looked into.
const MAX_NESTED: usize = 3;
/// How many files a reason names.
const NAMED: usize = 3;

/// What the entries looked at so far add up to.
#[derive(Default)]
pub(super) struct Found {
    pub files: Vec<Entry>,
    pub manifests: Vec<Entry>,
    pub paths: Vec<String>,
    not_yet: Vec<String>,
    programs: Vec<String>,
}

fn named(files: &[String]) -> String {
    let more = files.len().saturating_sub(NAMED);
    let mut text = files[..files.len().min(NAMED)].join(", ");
    if more > 0 {
        text.push_str(&format!(" and {more} more"));
    }
    text
}

impl Found {
    /// One file at `path`, `depth` packages down.
    pub fn file(
        &mut self,
        path: &str,
        bytes: Vec<u8>,
        depth: usize,
        budget: &mut Budget,
    ) -> Result<(), Refusal> {
        if depth <= 1 {
            self.note(path, &bytes, depth);
        }
        match look::look(path, &bytes) {
            Look::Game => {
                names::check(path)?;
                self.files.push(Entry {
                    path: path.to_owned(),
                    bytes,
                });
            }
            Look::NotYet(_) => self.not_yet.push(path.to_owned()),
            Look::Program(what) => self.programs.push(format!("{path}: {what}")),
            Look::Paper => {}
            Look::Refused(why) => {
                return Err(Refusal::Package(format!("{path} is refused: {why}")));
            }
            Look::Zip if depth >= MAX_NESTED => {
                self.programs
                    .push(format!("{path}: a package too deep inside others"));
            }
            Look::Zip => self.package(&bytes, depth, budget)?,
        }
        Ok(())
    }

    /// The entries of a package inside `depth` others.
    fn package(&mut self, bytes: &[u8], depth: usize, budget: &mut Budget) -> Result<(), Refusal> {
        for listed in zip::entries(bytes, budget)? {
            if !listed.folder {
                let unpacked = zip::read(bytes, &listed, budget)?;
                self.file(&listed.path, unpacked, depth + 1, budget)?;
            }
        }
        Ok(())
    }

    /// Keep a path of the package's own, and its manifest.
    fn note(&mut self, path: &str, bytes: &[u8], depth: usize) {
        if depth == 0 && bytes.starts_with(b"PK") {
            return;
        }
        self.paths.push(path.to_owned());
        let (folder, leaf) = path.rsplit_once('/').unwrap_or(("", path));
        if !folder.contains('/') && look::MANIFESTS.contains(&leaf) {
            self.manifests.push(Entry {
                path: path.to_owned(),
                bytes: bytes.to_vec(),
            });
        }
    }

    pub fn verdict(&self) -> Verdict {
        if !self.programs.is_empty() {
            Verdict::Program(named(&self.programs))
        } else if !self.not_yet.is_empty() {
            Verdict::Unsupported(named(&self.not_yet))
        } else if self.files.is_empty() {
            Verdict::Refused("nothing in it is for the game".to_owned())
        } else {
            Verdict::Files
        }
    }
}
