// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Loading a resource and its dependencies: a depth-first walk kept on a list of its own, not
//! on the thread's stack, so a chain of dependencies of any depth loads, each resource after
//! the ones it depends on. A name met again while its own dependencies load is a cycle.

use super::files::left_beside;
use super::{Assets, Bundle, LoadError, Loader, Source, movies, read_listed, version_of};
use romevi_script::manifest::Manifest;
use romevi_session::resource::{self, ResourceInfo, cache::CachedResource};
use std::collections::BTreeSet;

/// A resource being loaded: its manifest read, its dependencies asked for one by one.
struct Frame<'a> {
    name: String,
    source: Source<'a>,
    /// Which of the two names the manifest has.
    file: &'static str,
    /// The manifest's own text, kept for the players' copy.
    text: Vec<u8>,
    manifest: Manifest,
    /// How many of its dependencies were asked for.
    asked: usize,
}

/// The resources being loaded, outermost first, and their names to look up.
#[derive(Default)]
struct Walk<'a> {
    frames: Vec<Frame<'a>>,
    names: BTreeSet<String>,
}

impl<'a> Walk<'a> {
    fn push(&mut self, frame: Frame<'a>) {
        self.names.insert(frame.name.clone());
        self.frames.push(frame);
    }

    fn pop(&mut self) -> Option<Frame<'a>> {
        let frame = self.frames.pop()?;
        self.names.remove(&frame.name);
        Some(frame)
    }

    /// The cycle `name` closes: the names from its first place in the walk on, and itself.
    fn cycle(&self, name: &str) -> Vec<String> {
        let first = self
            .frames
            .iter()
            .position(|frame| frame.name == name)
            .unwrap_or(0);
        let mut cycle: Vec<String> = self.frames[first..]
            .iter()
            .map(|frame| frame.name.clone())
            .collect();
        cycle.push(name.to_owned());
        cycle
    }
}

impl<'a> Loader<'a, '_> {
    /// Load `name`, its dependencies first. What does not load is in `failed`, and so is each
    /// resource on the way that needed it.
    pub(super) fn visit(&mut self, name: &str) -> Result<(), LoadError> {
        let mut walk = Walk::default();
        let mut outcome = self.step_into(name, &mut walk);
        while let Some(frame) = walk.frames.last_mut() {
            if let Some(Err(error)) = outcome.take() {
                // The dependency it asked for last did not load: neither does it.
                let dependency = frame.manifest.dependencies[frame.asked - 1].clone();
                outcome = Some(Err(self.fail_top(&mut walk, dependency, error)));
                continue;
            }
            if let Some(dependency) = frame.manifest.dependencies.get(frame.asked).cloned() {
                frame.asked += 1;
                outcome = self.step_into(&dependency, &mut walk);
                continue;
            }
            if let Some(frame) = walk.pop() {
                outcome = Some(self.finish(frame));
            }
        }
        outcome.unwrap_or(Ok(()))
    }

    /// Start loading `name`: `None` when it joined the walk, or its outcome at once (it loaded
    /// or failed before, its name is wrong, it closes a cycle, or its manifest cannot be read).
    fn step_into(&mut self, name: &str, walk: &mut Walk<'a>) -> Option<Result<(), LoadError>> {
        if let Err(problem) = resource::check_name(name) {
            return Some(Err(problem.into()));
        }
        if self.bundles.contains_key(name) {
            return Some(Ok(()));
        }
        if let Some(reason) = self.failed.get(name) {
            return Some(Err(LoadError::Again(reason.clone())));
        }
        if walk.names.contains(name) {
            return Some(Err(LoadError::Cycle(walk.cycle(name))));
        }
        match self.open(name) {
            Ok(frame) => {
                walk.push(frame);
                None
            }
            Err(error) => {
                self.failed.insert(name.to_owned(), error.to_string());
                Some(Err(error))
            }
        }
    }

    /// `name`'s source and manifest: from the portal's assets, else from its folder.
    fn open(&self, name: &str) -> Result<Frame<'a>, LoadError> {
        let assets: &'a Assets = self.assets;
        let source = match assets.get(name) {
            Some(files) => Source::Memory(files),
            None => {
                let (folder, shown) = self.folders.locate(name)?;
                Source::Folder(folder, shown)
            }
        };
        let (file, text) = source.manifest()?;
        let mut manifest = Manifest::parse_file(file, &text)?;
        manifest.notes.extend(left_beside(&source, &manifest));
        Ok(Frame {
            name: name.to_owned(),
            source,
            file,
            text,
            manifest,
            asked: 0,
        })
    }

    /// The resource on top of the walk fails because `dependency` did not load (`error`): it
    /// leaves the walk, and its error, recorded, goes to the one that asked for it.
    fn fail_top(&mut self, walk: &mut Walk<'a>, dependency: String, error: LoadError) -> LoadError {
        let failed = match error {
            cycle @ LoadError::Cycle(_) => cycle,
            other => LoadError::Dependency {
                name: dependency,
                reason: other.to_string(),
            },
        };
        if let Some(frame) = walk.pop() {
            self.failed.insert(frame.name, failed.to_string());
        }
        failed
    }

    /// A resource whose dependencies all loaded: its files read and its bundle kept, or why not.
    fn finish(&mut self, frame: Frame<'a>) -> Result<(), LoadError> {
        let name = frame.name.clone();
        let done = self.bundle(frame);
        if let Err(error) = &done {
            self.failed.insert(name, error.to_string());
        }
        done
    }

    fn bundle(&mut self, frame: Frame<'a>) -> Result<(), LoadError> {
        let Frame {
            name,
            source,
            file,
            text,
            manifest,
            ..
        } = frame;
        let (files, ui) = read_listed(&source, &manifest, (file, text))?;
        let streamed = self.streamed(&source, &manifest)?;
        let movies = movies::read(&source, &manifest)?;
        let info = ResourceInfo {
            name: name.clone(),
            version_hash: version_of(&manifest, ui.as_ref(), &streamed, &movies),
        };
        let bundle = Bundle {
            scripts: CachedResource {
                info: info.clone(),
                files,
            },
            info,
            manifest,
            ui,
            streamed,
        };
        self.bundles.insert(name.clone(), bundle);
        self.order.push(name);
        Ok(())
    }
}
