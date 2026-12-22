// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Money, the hub's side (`world::money` holds the balances and their rules): the store in the
//! server's database (`store`), the hub's calls, and the console's `money` (`command`).
mod command;
mod store;
#[cfg(test)]
mod tests;

pub(crate) use command::command;
pub(crate) use store::Store;

use crate::app::Hub;
use crate::world::money::{Balances, Cause, Proposal, Refusal, Settings, account_key, dollars};

impl Hub {
    /// The balances. A server given no world file keeps them in memory.
    pub(crate) fn money(&self) -> &Store {
        self.money.get_or_init(|| {
            Store::memory().unwrap_or_else(|error| panic!("an in-memory database: {error}"))
        })
    }

    pub(crate) fn money_settings(&self) -> Settings {
        self.convars
            .read()
            .map(|convars| Settings::from_convars(&convars))
            .unwrap_or_else(|_| Settings::from_convars(&Default::default()))
    }

    /// A player of `account` joined: an account seen for the first time gets the start amounts.
    pub(crate) fn money_seen(&self, account: &str) {
        let Some(key) = account_key(account) else {
            return;
        };
        let settings = self.money_settings();
        // Off: no account is first seen, so the start amounts wait until it is on.
        if !settings.enabled {
            return;
        }
        let start = settings.start;
        if let Ok(balances) = self.money().seen(key, start) {
            debug!(
                "money",
                "account {key}: cash {}, bank {}",
                dollars(balances.cash),
                dollars(balances.bank)
            );
        }
    }

    /// A player's game changed its own money: put it to the resources, then make it or refuse
    /// it. Money the game handed out is refused at once when `money_from_game` is off, and
    /// every change when the server keeps no money (`money_enabled` off): no resource is asked.
    #[allow(
        dead_code,
        reason = "the players' games report their own changes later"
    )]
    pub(crate) fn money_proposed(&self, proposal: Proposal) {
        let settings = self.money_settings();
        if !settings.enabled || (proposal.cause == Cause::Gain && !settings.from_game) {
            let _ = self.settle_money(proposal, true);
            return;
        }
        match self.resources.get() {
            Some(service) => {
                if let Err(proposal) = service.money(proposal) {
                    warn!(
                        "money",
                        "the resources' queue is full; a change of money was refused"
                    );
                    let _ = self.settle_money(proposal, true);
                }
            }
            None => {
                let _ = self.settle_money(proposal, false);
            }
        }
    }

    /// The resources answered `proposal` (`refused` when one did): make it, or keep the server's
    /// balances. The old and the new balances, or why not.
    pub(crate) fn settle_money(
        &self,
        proposal: Proposal,
        refused: bool,
    ) -> Result<(Balances, Balances), Refusal> {
        let settings = self.money_settings();
        let made = if !settings.enabled {
            Err(Refusal::Unsupported)
        } else if refused || (proposal.cause == Cause::Gain && !settings.from_game) {
            Err(Refusal::Refused)
        } else {
            self.money().change(
                &proposal.account,
                Some(settings.start),
                proposal.change,
                proposal.cause,
            )
        };
        if let Err(why) = made {
            debug!(
                "money",
                "#{}'s game changed their money ({}): refused ({}); the server's balances stay",
                proposal.player,
                proposal.cause.name(),
                why.word()
            );
        }
        made
    }
}
