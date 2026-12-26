// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fires a resource keeps burning for a time (`World.StartFire` with a duration, `StopFire`,
//! `StopFiresNear`, `GetFires`): the world's rules called under its lock with the time, and
//! carried out.
use std::time::{Duration, Instant};

use crate::app::Hub;
use crate::world::blasts::lasting::Full;
use crate::world::rules::blasts::lasting::Listed;

impl Hub {
    /// Resource `resource`'s fire at `at`, blamed on player `owner`, burning for `duration`: its
    /// id, or the limit it would pass.
    pub(crate) fn start_lasting_fire(
        &self,
        resource: &str,
        (at, owner): ([f32; 3], Option<u64>),
        duration: Duration,
    ) -> Result<u32, Full> {
        let moment = self.moment();
        let (started, decisions) =
            self.world(|world| world.start_lasting_fire(resource, (at, owner), duration, moment));
        self.dispatch(decisions);
        started
    }

    /// Resource `resource`'s lasting fire `id` put out; false when it has no such fire.
    pub(crate) fn stop_lasting_fire(&self, resource: &str, id: u32) -> bool {
        let (stopped, decisions) = self.world(|world| world.stop_lasting_fire(resource, id));
        self.dispatch(decisions);
        stopped
    }

    /// Whatever burns within `radius` of `at` in bucket `bucket` put out: how many lasting fires
    /// ended.
    pub(crate) fn stop_fires_near(&self, at: [f32; 3], radius: f32, bucket: u32) -> usize {
        let (count, decisions) = self.world(|world| world.stop_fires_near(at, radius, bucket));
        self.dispatch(decisions);
        count
    }

    /// Resource `resource`'s lasting fires, by id.
    pub(crate) fn lasting_fires(&self, resource: &str) -> Vec<Listed> {
        self.world(|world| world.lasting_fires(resource, Instant::now()))
    }
}
