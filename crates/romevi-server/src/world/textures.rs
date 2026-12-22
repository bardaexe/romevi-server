// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which of the game's textures show a streamed texture instead: one map for the world, kept by
//! the server and sent whole to every game (`Order::TextureReplacements`), to a game whose push
//! stream opens later too.
//!
//! An original is a texture's 64-bit key (the game's own or a streamed one's); its replacement
//! is the name of a `.dds` file a running resource streams. Each entry belongs to the resource
//! that set it: `Textures.Replace` from a script, or a `.dds` file its manifest's `replace`
//! lists (the file stands in for the game's texture of its own name). The last resource to
//! replace an original wins while it runs; when it stops, the one before it shows again.

use super::decisions::Decisions;
use romevi_session::Order;
use romevi_session::order::{
    MAX_TEXTURE_NAME, MAX_TEXTURE_REPLACEMENTS, TextureReplacement, TextureReplacements,
};
use romevi_session::packet::{MAX_PACKET, ToClient};
use std::collections::{BTreeMap, BTreeSet};

/// The most bytes one entry takes in the order's JSON: `{"original":`, twenty digits,
/// `,"texture":"`, the longest name, `"}` and a comma.
const MAX_ENTRY_BYTES: usize = 12 + 20 + 12 + MAX_TEXTURE_NAME + 2 + 1;
/// Room for the packet around the entries: `{"t":"order","order":"textureReplacements",
/// "entries":[]}` is 58 bytes.
const AROUND_ENTRIES: usize = 64;

/// Why a replacement was refused, in words for the console.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The server forbids replacing the game's own assets (`assets_replace off`).
    Forbidden,
    /// No running resource streams a texture of that name.
    NotStreamed,
    /// The server keeps [`MAX_TEXTURE_REPLACEMENTS`] already, or the map would not fit one
    /// packet.
    Full,
}

impl Refusal {
    /// The refusal's words.
    pub(crate) fn words(self) -> &'static str {
        match self {
            Refusal::Forbidden => {
                "this server forbids replacing the game's own assets (`assets_replace off`)"
            }
            Refusal::NotStreamed => "no running resource streams a texture of that name",
            Refusal::Full => "the server keeps as many texture replacements as it can",
        }
    }
}

/// One resource's replacement of an original.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Claim {
    resource: String,
    texture: String,
    /// Set by the resource's manifest (`replace`), not by a script.
    listed: bool,
}

/// One entry of the map as scripts read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Replacement {
    pub(crate) original: u64,
    pub(crate) texture: String,
    pub(crate) resource: String,
}

/// The map, and what the games were last sent.
#[derive(Debug, Default)]
pub(crate) struct Textures {
    /// Per original, its claims, the one in force last.
    claims: BTreeMap<u64, Vec<Claim>>,
    /// The names of the textures the running resources stream, lowercase.
    streamed: BTreeSet<String>,
    /// The map as last sent.
    sent: Vec<TextureReplacement>,
}

impl Textures {
    /// The running resources stream `streamed` (texture names, lowercase), and each of `listed`
    /// is a resource's manifest naming one in `replace` (`(resource, name)`): those stand in for
    /// the game's texture of their name, below any script's replacement of it.
    pub(crate) fn streamed(
        &mut self,
        streamed: BTreeSet<String>,
        listed: &[(String, String)],
    ) -> Decisions {
        self.streamed = streamed;
        for claims in self.claims.values_mut() {
            claims.retain(|claim| !claim.listed);
        }
        for (resource, name) in listed {
            let claim = Claim {
                resource: resource.clone(),
                texture: name.to_ascii_lowercase(),
                listed: true,
            };
            let key = romevi_natives::texture_key(name);
            self.claims.entry(key).or_default().insert(0, claim);
        }
        self.claims.retain(|_, claims| !claims.is_empty());
        self.changed()
    }

    /// Resource `resource` shows streamed texture `texture` where `original` was named.
    /// `allowed`: the owner allows replacing the game's own assets.
    pub(crate) fn replace(
        &mut self,
        resource: &str,
        original: u64,
        texture: &str,
        allowed: bool,
    ) -> Result<Decisions, Refusal> {
        if !allowed {
            return Err(Refusal::Forbidden);
        }
        let texture = texture.to_ascii_lowercase();
        if !self.streamed.contains(&texture) {
            return Err(Refusal::NotStreamed);
        }
        if !self.claims.contains_key(&original) && self.claims.len() >= MAX_TEXTURE_REPLACEMENTS {
            return Err(Refusal::Full);
        }
        let before = self.claims.get(&original).cloned();
        let claims = self.claims.entry(original).or_default();
        claims.retain(|claim| claim.listed || claim.resource != resource);
        claims.push(Claim {
            resource: resource.to_owned(),
            texture,
            listed: false,
        });
        if !self.fits() {
            match before {
                Some(before) => self.claims.insert(original, before),
                None => self.claims.remove(&original),
            };
            return Err(Refusal::Full);
        }
        Ok(self.changed())
    }

    /// Resource `resource` takes its replacement of `original` back; none when it had none.
    pub(crate) fn restore(&mut self, resource: &str, original: u64) -> Option<Decisions> {
        let claims = self.claims.get_mut(&original)?;
        let before = claims.len();
        claims.retain(|claim| claim.listed || claim.resource != resource);
        if claims.len() == before {
            return None;
        }
        self.claims.retain(|_, claims| !claims.is_empty());
        Some(self.changed())
    }

    /// Resource `resource` stopped: every replacement it set goes.
    pub(crate) fn resource_stopped(&mut self, resource: &str) -> Decisions {
        for claims in self.claims.values_mut() {
            claims.retain(|claim| claim.resource != resource);
        }
        self.claims.retain(|_, claims| !claims.is_empty());
        self.changed()
    }

    /// The texture standing in for `original`, if any.
    pub(crate) fn replacement(&self, original: u64) -> Option<&str> {
        self.claims
            .get(&original)
            .and_then(|claims| claims.last())
            .map(|claim| claim.texture.as_str())
    }

    /// Every replacement in force, by original.
    pub(crate) fn replacements(&self) -> Vec<Replacement> {
        self.claims
            .iter()
            .filter_map(|(original, claims)| {
                claims.last().map(|claim| Replacement {
                    original: *original,
                    texture: claim.texture.clone(),
                    resource: claim.resource.clone(),
                })
            })
            .collect()
    }

    /// What a game whose push stream opens is sent: the map, when there is one.
    pub(crate) fn for_join(&self) -> Option<Order> {
        (!self.claims.is_empty()).then(|| self.order())
    }

    /// Whether the map fits one packet: surely when every entry could be its longest, else as
    /// it encodes.
    fn fits(&self) -> bool {
        self.claims.len() * MAX_ENTRY_BYTES + AROUND_ENTRIES <= MAX_PACKET
            || ToClient::Order(self.order()).encode().is_ok()
    }

    /// The map as the games are sent it.
    fn order(&self) -> Order {
        let entries = self
            .replacements()
            .into_iter()
            .map(|replacement| TextureReplacement {
                original: replacement.original,
                texture: replacement.texture,
            })
            .collect();
        Order::TextureReplacements(TextureReplacements { entries })
    }

    /// Every game is sent the map when it is not what they were sent last.
    fn changed(&mut self) -> Decisions {
        let mut decisions = Decisions::default();
        let Order::TextureReplacements(now) = self.order() else {
            return decisions;
        };
        if now.entries != self.sent {
            self.sent = now.entries.clone();
            decisions.everyone.push(Order::TextureReplacements(now));
        }
        decisions
    }
}

#[cfg(test)]
mod tests;
