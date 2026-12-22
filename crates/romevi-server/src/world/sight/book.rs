// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the world keeps of sight: the occluder boxes and the scene made of them, the resources'
//! marks, the shots heard lately, and what the cover checks counted.
use std::sync::Arc;

use super::loud::Shots;
use super::scene::Ground;
use super::{Marks, Occluders, Scene};

/// The world's part of sight.
#[derive(Debug, Default)]
pub(crate) struct Book {
    pub(crate) occluders: Occluders,
    /// The scene of the boxes, made again whole when one changes.
    scene: Arc<Scene>,
    /// The marks, copied when one changes: a view takes the `Arc`.
    marks: Arc<Marks>,
    /// The baked map, once one is loaded.
    ground: Ground,
    epoch: u64,
    pub(crate) counts: Counts,
    /// Who fired lately, heard how far.
    pub(crate) shots: Shots,
}

/// What the cover checks did since the server started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Hits refused for cover or for a target the shooter was not shown.
    pub(crate) refused: u64,
    /// Hits `hit_cover log` took that `refuse` would have refused.
    pub(crate) would_refuse: u64,
    /// Players an explosion did not hurt because cover stood between.
    pub(crate) shielded: u64,
}

impl Book {
    /// The scene now.
    pub(crate) fn scene(&self) -> Arc<Scene> {
        Arc::clone(&self.scene)
    }

    /// The marks now.
    pub(crate) fn marks(&self) -> Arc<Marks> {
        Arc::clone(&self.marks)
    }

    /// The marks, to change: views made after see the change.
    pub(crate) fn marks_mut(&mut self) -> &mut Marks {
        Arc::make_mut(&mut self.marks)
    }

    /// The boxes changed: a new scene, with the next epoch.
    pub(crate) fn rebuild(&mut self) {
        self.epoch += 1;
        self.scene = Arc::new(Scene::with_ground(
            &self.occluders,
            self.epoch,
            self.ground.clone(),
        ));
    }

    /// The baked map (and its cache) from now: a new scene.
    pub(crate) fn set_ground(&mut self, ground: Ground) {
        self.ground = ground;
        self.rebuild();
    }

    /// The baked map, if one is loaded, and its cache.
    pub(crate) fn ground(&self) -> &Ground {
        &self.ground
    }
}
