// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

pub(crate) const HEIGHT: std::ops::RangeInclusive<f32> = -1000.0..=10_000.0; // B-e §1.2 HEIGHT
#[derive(Debug, Default)] pub(crate) struct MotionCheck {} // B-e §1.3 MotionCheck
impl MotionCheck { // B-e stub
    pub(crate) fn accept(&mut self, pose: Option<romevi_session::Transform>, now: std::time::Instant) -> bool { todo!("B-e §1.4 accept") }
    pub(crate) fn authorize_teleport(&mut self, pose: romevi_session::Transform, now: std::time::Instant) -> bool { todo!("B-e §1.5 authorize_teleport") }
    pub(crate) fn restart(&mut self) { todo!("B-e §1.6 restart") }
} // B-e stub
pub(crate) fn sanitize(pose: romevi_session::Transform) -> romevi_session::Transform { todo!("B-e §1.7 sanitize") }
