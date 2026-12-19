// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's weapon attachments (protocol 21): the game's attachment items (parts, decorations,
//! kits: each the 32-bit hash of its name) a resource put on the weapon the server gave the
//! player. The server keeps them with the weapon and tells every game
//! ([`crate::Order::WeaponAttachments`]); each game puts them on that player's weapon object,
//! the player's own and their stand-in in every other game.
//!
//! The protocol checks the shape only ([`check`]): which attachment fits which weapon is the
//! game's own data to say, and a game skips one its weapon does not take.

/// The most attachments one weapon carries: the game's own request to change a weapon object's
/// attachments holds 40 keys (read from the add and remove natives' handlers, build 1.0.2.1).
pub const MAX_WEAPON_ATTACHMENTS: usize = 40;

/// Why a list is no list of weapon attachments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WeaponAttachmentsProblem {
    #[error("a weapon has at most {MAX_WEAPON_ATTACHMENTS} attachments; this list has {0}")]
    TooMany(usize),
    #[error("a weapon attachment is never 0")]
    Zero,
    #[error("attachment {0:08X} is in the list twice")]
    Twice(u32),
}

/// Whether `attachments` is a list of weapon attachments: at most [`MAX_WEAPON_ATTACHMENTS`],
/// none 0, none twice. An empty list is one: the weapon has none.
pub fn check(attachments: &[u32]) -> Result<(), WeaponAttachmentsProblem> {
    if attachments.len() > MAX_WEAPON_ATTACHMENTS {
        return Err(WeaponAttachmentsProblem::TooMany(attachments.len()));
    }
    for (index, attachment) in attachments.iter().enumerate() {
        if *attachment == 0 {
            return Err(WeaponAttachmentsProblem::Zero);
        }
        if attachments[..index].contains(attachment) {
            return Err(WeaponAttachmentsProblem::Twice(*attachment));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_holds_up_to_forty_attachments_none_zero_none_twice() {
        assert_eq!(check(&[]), Ok(()));
        let full: Vec<u32> = (1..=MAX_WEAPON_ATTACHMENTS as u32).collect();
        assert_eq!(check(&full), Ok(()));
        let mut over = full;
        over.push(u32::MAX);
        assert_eq!(
            check(&over),
            Err(WeaponAttachmentsProblem::TooMany(
                MAX_WEAPON_ATTACHMENTS + 1
            ))
        );
        assert_eq!(check(&[3, 0]), Err(WeaponAttachmentsProblem::Zero));
        assert_eq!(check(&[3, 4, 3]), Err(WeaponAttachmentsProblem::Twice(3)));
    }
}
