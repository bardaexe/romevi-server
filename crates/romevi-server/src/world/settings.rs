// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world's settings: each part declares its own; they are listed here once, in the order
//! the console and the reference show them.
use crate::config::{
    Setting,
    registry::{concat, count},
};

/// Every part's settings, in order.
const PARTS: &[&[Setting]] = &[
    super::service::SETTINGS,
    super::fights::SETTINGS,
    super::sight::SETTINGS,
    super::blasts::SETTINGS,
    super::entities::LIFETIME_SETTINGS,
    super::entities::bounds::REPORT_SETTINGS,
    super::motion::SETTINGS,
    super::objects::map::SETTINGS,
    super::buckets::SETTINGS,
    super::entities::LIMIT_SETTINGS,
    super::streets::SETTINGS,
    super::events::SETTINGS,
    super::entities::known_models::MODEL_SETTINGS,
    &super::features::SETTINGS,
    super::features::aim::SETTINGS,
    super::respawns::SETTINGS,
    super::radio::SETTINGS,
    super::money::SETTINGS,
    super::gameui::SETTINGS,
    super::gameui::pause::SETTINGS,
    super::phone::SETTINGS,
    super::budgets::SETTINGS,
];

/// The world's settings.
pub(crate) static SETTINGS: [Setting; count(PARTS)] = concat(PARTS);

/// The world's setting `name`, if it is one.
pub(crate) fn setting(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.name == name)
}

/// What the world's setting `name` is when nothing sets it, as server.toml would write it.
pub(crate) fn default_of(name: &str) -> Option<String> {
    setting(name)?.default.shown()
}
