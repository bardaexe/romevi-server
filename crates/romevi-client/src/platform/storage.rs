// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which save scope the game runs with. The runtime asks before the game loads its saves: a
//! server's world (32 hex characters, kept in lower case) or none (single player).

use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Single player: the game's own saves.
    None,
    /// Online: the saves of this server's world, apart from single-player ones.
    Server(String),
}

static SCOPE: OnceLock<Scope> = OnceLock::new();

/// A server's world id as the runtime passes it: 32 hex digits.
pub(crate) const WORLD_ID_DIGITS: usize = 32;

/// Check what the runtime passes. `None` refuses it.
pub fn parse(online: u32, world: &[u8]) -> Option<Scope> {
    match online {
        0 if world.is_empty() => Some(Scope::None),
        1 if world.len() == WORLD_ID_DIGITS && world.iter().all(u8::is_ascii_hexdigit) => Some(
            Scope::Server(String::from_utf8_lossy(world).to_ascii_lowercase()),
        ),
        _ => None,
    }
}

/// Keep the scope. The runtime asks once; asking again is accepted only with the same scope.
pub fn accept(scope: &Scope) -> bool {
    SCOPE.get_or_init(|| scope.clone()) == scope
}

/// The scope the game runs with, once the runtime said.
pub fn current() -> Option<&'static Scope> {
    SCOPE.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_32_hex_world_or_no_world() {
        assert_eq!(parse(0, b""), Some(Scope::None));
        assert_eq!(
            parse(1, b"0123456789ABCDEF0123456789abcdef"),
            Some(Scope::Server("0123456789abcdef0123456789abcdef".into()))
        );
        assert_eq!(parse(1, b"0123456789abcdef"), None);
        assert_eq!(parse(1, b"0123456789abcdef0123456789abcdeg"), None);
        assert_eq!(parse(0, b"x"), None);
        assert_eq!(parse(2, b""), None);
    }
}
