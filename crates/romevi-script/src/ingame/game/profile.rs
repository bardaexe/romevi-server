// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of the in-game functions in this player's game, for a developer who switched them on
//! on their own PC: a file a minute in a folder there. No server starts one or hears of it.

use crate::recording::{self, ResourceRecording};
use romevi_pluto::record::Recorder;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// How much of the game goes into one file.
const EACH_FILE: Duration = Duration::from_secs(60);
/// The most resources recorded at once; the server decides how many it sends, not how much of this PC
/// they take. They share the places of a recording.
const RESOURCES: usize = 50;

/// What is being recorded. Dropping it writes the last file.
pub(super) struct Recordings {
    folder: PathBuf,
    /// The recorders, by resource; one of a resource that stopped is held here alone, until its part
    /// is written.
    recorders: BTreeMap<String, Arc<Recorder>>,
    /// The parts of resources that stopped and started again within one file.
    parts: Vec<ResourceRecording>,
    /// When the file under way began (the frame's time).
    began: Option<Duration>,
    /// The file being written. Waited for before this library may go.
    writing: Option<JoinHandle<std::io::Result<String>>>,
}

impl Recordings {
    pub(super) fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            recorders: BTreeMap::new(),
            parts: Vec::new(),
            began: None,
            writing: None,
        }
    }

    /// `resource` has a state of its own now, recorded by `recorder`.
    pub(super) fn follow(&mut self, resource: &str, recorder: &Arc<Recorder>) {
        if self.recorders.len() >= RESOURCES && !self.recorders.contains_key(resource) {
            return;
        }
        recorder.start(recording::limits(RESOURCES));
        let before = self
            .recorders
            .insert(resource.to_owned(), Arc::clone(recorder));
        let kept: usize = self
            .parts
            .iter()
            .map(|part| part.recorded.nodes.len())
            .sum();
        self.parts.extend(
            before
                .and_then(|before| part(resource, &before))
                .filter(|part| kept + part.recorded.nodes.len() <= recording::NODES_TOGETHER),
        );
    }

    /// A frame at `now`: the file under way is written once it is long enough. What to say of the one
    /// before, if anything.
    pub(super) fn frame(&mut self, now: Duration) -> Option<String> {
        let began = *self.began.get_or_insert(now);
        if now.saturating_sub(began) < EACH_FILE {
            return None;
        }
        self.began = Some(now);
        let said = self.written();
        let recordings = self.take();
        if !recordings.is_empty() {
            let folder = self.folder.clone();
            // Without a thread there is no file, and the game goes on.
            self.writing = std::thread::Builder::new()
                .name("romevi-profile".into())
                .spawn(move || recording::write(&folder, &time(), &recordings))
                .ok();
        }
        said
    }

    /// Every part recorded; those that still run go on into the next file.
    fn take(&mut self) -> Vec<ResourceRecording> {
        let mut recordings = std::mem::take(&mut self.parts);
        self.recorders.retain(|resource, recorder| {
            recordings.extend(part(resource, recorder));
            let runs = Arc::strong_count(recorder) > 1;
            if runs {
                recorder.start(recording::limits(RESOURCES));
            }
            runs
        });
        recordings
    }

    /// The file being written, waited for: what to say of it.
    fn written(&mut self) -> Option<String> {
        let written = self.writing.take()?.join().ok()?;
        Some(match written {
            Ok(name) => format!(
                "in-game functions recorded: {}",
                self.folder.join(name).display()
            ),
            Err(error) => format!("the recording of in-game functions was not written: {error}"),
        })
    }
}

impl Drop for Recordings {
    /// The rest is written here and now: the library may be unloaded next.
    fn drop(&mut self) {
        self.written();
        let recordings = self.take();
        if !recordings.is_empty() {
            let _ = recording::write(&self.folder, &time(), &recordings);
        }
    }
}

/// What `recorder` recorded of `resource`, if it ran anything.
fn part(resource: &str, recorder: &Recorder) -> Option<ResourceRecording> {
    let recorded = recorder.stop()?;
    (!recorded.nodes.is_empty()).then(|| ResourceRecording {
        resource: resource.to_owned(),
        recorded,
    })
}

/// The file's name: seconds since 1970, as many digits for centuries.
fn time() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap_or_default().as_secs().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Sandbox, sandbox::INSTRUCTIONS};
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn each_file_holds_its_part_and_the_last_is_written_at_the_end() {
        let folder = std::env::temp_dir().join(format!("romevi-ingame-{}", std::process::id()));
        let sandbox = Sandbox::for_game(Arc::new(AtomicUsize::new(INSTRUCTIONS)), false).unwrap();
        let mut recordings = Recordings::new(folder.clone());
        recordings.follow("race", sandbox.recorder());
        let run = || {
            let code = "local function lap() return 1 end return lap()";
            let function = sandbox.lua.load(code).into_function().unwrap();
            let thread = sandbox.lua.create_thread(function).unwrap();
            sandbox.resume(&thread, mlua::MultiValue::new()).unwrap();
        };
        run();
        assert_eq!(recordings.frame(Duration::ZERO), None);
        assert!(recordings.writing.is_none(), "too short yet");
        assert_eq!(recordings.frame(EACH_FILE), None);
        let said = recordings.frame(EACH_FILE * 2).unwrap();
        assert!(said.ends_with(".speedscope.json"), "{said}");
        assert!(recordings.writing.is_none(), "nothing ran in the second");
        std::fs::remove_dir_all(&folder).unwrap();
        run();
        drop(recordings);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
