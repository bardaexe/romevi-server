// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Control from the portal, in the two processes that take it: the running server and the small
//! one that keeps it (`bin/romevi-server/mind.rs`), which answers while the server is down.
//!
//! Nothing listens for it. Each asks the portal for orders over https ([`link`]), with the
//! server's license key, and the portal holds the request until there is one. An order is checked
//! here again before it counts ([`order::check`]): whether the owner lets the portal control this
//! server at all, with which rights and whose ([`settings::Control`]). What needs only the
//! server's folder is answered by [`desk::Desk`], the same in both; the rest is `app::panel`'s and
//! the keeper's.
//!
//! Secrets are replaced and never read out ([`secrets`]). What an order carries is not logged.
pub mod desk;
pub(crate) mod edit;
pub(crate) mod folder;
pub(crate) mod history;
pub mod link;
pub mod logs;
pub mod order;
pub(crate) mod pieces;
pub(crate) mod private;
pub(crate) mod secrets;
pub mod settings;
pub(crate) mod template;
pub(crate) mod unpack;

#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod tests;

pub(crate) use settings::SETTINGS;
