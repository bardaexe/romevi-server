// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Server` (`romevi-script/src/api/server.lua`): a setting's value as
//! `Server.GetSetting` reads it (`P.worldSetting`), and the random bytes of
//! `Server.RandomToken` (`P.randomToken`).

use crate::app::Hub;
use romevi_script::mlua;
use std::sync::Weak;

/// The most random bytes `Server.RandomToken` gives at once; `server.lua` checks the count.
const MAX_TOKEN_BYTES: usize = 64;

/// Add `P.worldSetting` and `P.randomToken` to a server resource's primitives.
pub(in crate::resources) fn primitives(
    lua: &mlua::Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let server = world.cloned();
    table.set(
        "worldSetting",
        lua.create_function(move |_, setting: String| {
            let shared = server.as_ref().and_then(Weak::upgrade);
            Ok(match setting.as_str() {
                "sv_maxclients" => shared.map(|shared| {
                    shared
                        .capacity
                        .load(std::sync::atomic::Ordering::Acquire)
                        .to_string()
                }),
                "sv_hostname" => shared.map(|shared| shared.name()),
                _ => crate::world::default_of(&setting),
            })
        })?,
    )?;
    table.set(
        "randomToken",
        lua.create_function(|_, count: usize| random_token(count).map_err(mlua::Error::runtime))?,
    )?;
    Ok(())
}

/// `count` bytes (1 to [`MAX_TOKEN_BYTES`]) from the operating system's secure random source,
/// as lower-case hex: two characters a byte.
fn random_token(count: usize) -> Result<String, String> {
    if !(1..=MAX_TOKEN_BYTES).contains(&count) {
        return Err(format!("give 1 to {MAX_TOKEN_BYTES} bytes, not {count}"));
    }
    let mut bytes = [0u8; MAX_TOKEN_BYTES];
    getrandom::fill(&mut bytes[..count])
        .map_err(|error| format!("the system gave no random numbers ({error})"))?;
    Ok(bytes[..count]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_lower_case_hex_two_characters_a_byte_and_differs_each_time() {
        let token = random_token(16).unwrap();
        assert_eq!(token.len(), 32);
        assert!(
            token
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        );
        assert_ne!(token, random_token(16).unwrap());
        assert_eq!(
            random_token(MAX_TOKEN_BYTES).unwrap().len(),
            2 * MAX_TOKEN_BYTES
        );
        assert!(random_token(0).is_err());
        assert!(random_token(MAX_TOKEN_BYTES + 1).is_err());
    }
}
