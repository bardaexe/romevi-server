// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's money behind [`Wallet`]: the wallet and the bank read, the wallet set and the bank
//! raised, with the game's own money code (`romevi_game::money`).

use romevi_game::image::Image;

use super::keep::{Held, Wallet};

pub(super) struct GameWallet<'a> {
    image: &'a Image,
}

impl<'a> GameWallet<'a> {
    /// The wallet of the game whose image is `image`. Only made inside the frame tick, on the
    /// game's main thread.
    pub(super) fn new(image: &'a Image) -> Self {
        Self { image }
    }
}

fn held(held: romevi_game::money::Held) -> Held {
    Held {
        cash: held.cash,
        bank: held.bank,
    }
}

impl Wallet for GameWallet<'_> {
    fn read(&mut self) -> Option<Held> {
        // SAFETY: on the game's main thread, from the frame tick, as `GameWallet` is made.
        match unsafe { romevi_game::money::read(self.image) } {
            Ok(found) => Some(held(found)),
            Err(error) => {
                tracing::debug!("money: the game's money was not read: {error}");
                None
            }
        }
    }

    fn set_cash(&mut self, cash: i64) -> Option<Held> {
        // SAFETY: as in `read`.
        match unsafe { romevi_game::money::set_cash(self.image, cash) } {
            Ok(found) => Some(held(found)),
            Err(error) => {
                tracing::warn!("money: the server's cash was not put in the game: {error}");
                None
            }
        }
    }

    fn set_bank(&mut self, bank: i64) -> Option<Held> {
        if !romevi_game::money::bank_available(self.image) {
            return None;
        }
        // SAFETY: as in `read`.
        match unsafe { romevi_game::money::set_bank(self.image, bank) } {
            Ok(found) => Some(held(found)),
            Err(error) => {
                tracing::warn!("money: the server's bank was not put in the game: {error}");
                None
            }
        }
    }
}
