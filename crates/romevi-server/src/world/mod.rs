// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world's rules. For now: what is decided for the players' push streams (`decisions`) and
//! the world as its database keeps it (`service`); the entities, the players' views of them, and
//! the motion checks.
pub(crate) mod blasts;
pub(crate) mod buckets;
pub(crate) mod decisions;
pub(crate) mod entities;
pub(crate) mod features;
pub(crate) mod fights;
pub(crate) mod gameui;
pub(crate) mod money;
pub(crate) mod motion;
pub(crate) mod objects;
pub(crate) mod peds;
pub(crate) mod routing;
pub(crate) mod service;
pub(crate) mod streets;
pub(crate) mod vehicles;
pub(crate) mod views;
pub(crate) use service::{Service, Settings, now};
