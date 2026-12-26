// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The profile store and the keys kept in it: the server key and the sign-in key.
use anyhow::{Context, Result};
use romevi_server::identity::auth::{Auth, PortalKeys, portal::DEFAULT_PORTAL};
use romevi_server::portal::players::PublicProfiles;
use std::path::Path;
use std::sync::Arc;

/// The profile store with sign-in. `blocked`: the extra name words of server.toml. Without a portal
/// (the tools that only read the store) no portal keys are fetched.
pub(crate) fn open_accounts(path: &Path, blocked: &[String], portal: Option<&str>) -> Result<Auth> {
    let rules = romevi_server::identity::names::Rules::default().with_words(&blocked.join("\n"));
    let store = romevi_server::store::accounts::Store::open(path, rules)
        .with_context(|| format!("opening {}", path.display()))?;
    let keys = match portal {
        Some(url) => PortalKeys::online(url, &store),
        None => PortalKeys::fixed(DEFAULT_PORTAL, Vec::new()),
    };
    let auth = Auth::new(store, keys)?;
    if let Some(url) = portal {
        // Until the license is in use, and without one.
        auth.asker.ask_of(Arc::new(PublicProfiles::of(url)));
    }
    Ok(auth)
}

/// The server's identity: its key, kept in the profile store, and a certificate made from it.
pub(crate) fn server_identity(
    store: &romevi_server::store::accounts::Store,
) -> Result<romevi_quic::Identity> {
    let seed = store.transport_secret().context("reading the server key")?;
    romevi_quic::Identity::from_seed(&seed).context("making the server's certificate")
}
