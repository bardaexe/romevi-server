//! Which save scope the game runs with. The runtime asks before the game loads its saves: a
//! roleplay world (32 hex characters, kept in lower case) or none.

use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// No roleplay world.
    None,
    Roleplay(String),
}

static SCOPE: OnceLock<Scope> = OnceLock::new();

/// Check what the runtime passes. `None` refuses it.
pub fn parse(roleplay: u32, world: &[u8]) -> Option<Scope> {
    match roleplay {
        0 if world.is_empty() => Some(Scope::None),
        1 if world.len() == 32 && world.iter().all(u8::is_ascii_hexdigit) => {
            Some(Scope::Roleplay(String::from_utf8_lossy(world).to_ascii_lowercase()))
        }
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
        assert_eq!(parse(1, b"0123456789ABCDEF0123456789abcdef"), Some(Scope::Roleplay("0123456789abcdef0123456789abcdef".into())));
        assert_eq!(parse(1, b"0123456789abcdef"), None);
        assert_eq!(parse(1, b"0123456789abcdef0123456789abcdeg"), None);
        assert_eq!(parse(0, b"x"), None);
        assert_eq!(parse(2, b""), None);
    }
}
