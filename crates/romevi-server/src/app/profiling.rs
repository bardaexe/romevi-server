// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' figures and recordings for whoever shows them: the console, and the owner's panel.

use super::Hub;
use crate::resources::profiling::Wish;
pub(crate) use crate::resources::{
    figures::{Figures, ResourceFigures},
    profiling::{FOLDER, ProfileStatus},
};
use std::sync::Arc;

/// What is said when the resources' thread cannot take a wish now.
const NOT_TAKEN: &str = "the resources did not answer; try again in a moment";

impl Hub {
    /// Every running resource's figures, as last worked out (every two seconds).
    pub(crate) fn resource_figures(&self) -> Arc<Figures> {
        self.profiling.figures()
    }

    /// Record the functions of `resource` (none: of all that run) for `seconds` (none: 30).
    pub(crate) fn profile_start(
        &self,
        resource: Option<String>,
        seconds: Option<u32>,
    ) -> Result<ProfileStatus, String> {
        self.profile_wish(Wish::start(resource, seconds)?)
    }

    /// End the recording before its time.
    pub(crate) fn profile_stop(&self) -> Result<ProfileStatus, String> {
        self.profile_wish(Wish::Stop)
    }

    /// The recording under way, or the last one.
    pub(crate) fn profile_status(&self) -> ProfileStatus {
        self.profiling.status()
    }

    fn profile_wish(&self, wish: Wish) -> Result<ProfileStatus, String> {
        let expected = wish.expected(self.profile_status());
        self.resources
            .get()
            .ok_or_else(|| "this server runs no resources".to_owned())?
            .profile(wish, expected)
            .unwrap_or_else(|| Err(NOT_TAKEN.to_owned()))
    }
}
