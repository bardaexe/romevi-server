// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Money, the hub's side (`world::money` holds the balances and their rules): the store in the
//! server's database (`store`), the hub's calls, the players' games (`game`: told the balances,
//! and what they report of their own money; `event`: cash of the game's street events;
//! `fill_up`: what a fill-up at a gas station costs), and the console's `money` (`command`).
mod command;
mod event;
mod fill_up;
#[cfg(test)]
mod fill_up_tests;
mod game;
#[cfg(test)]
pub(in crate::app) mod game_tests;
#[cfg(test)]
mod repair_tests;
mod store;
#[cfg(test)]
mod tests;

pub(crate) use command::command;
pub(crate) use store::Store;

use crate::app::Hub;
use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::money::{
    Answer, Balances, Cause, Change, FROM_GAME, FromGame, Proposal, Refusal, Settings, account_key,
    dollars,
};
use romevi_session::PlayerId;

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

    /// Change `account`'s balances (`store::Store::change`), then tell its players' games the
    /// new ones. Every change of money goes through here.
    pub(crate) fn change_money(
        &self,
        account: &str,
        start: Option<Balances>,
        change: Change,
        cause: Cause,
    ) -> Result<(Balances, Balances), Refusal> {
        let made = self.money().change(account, start, change, cause);
        if made.is_ok() {
            // The game made the change itself: it holds what it is told.
            let holds = matches!(cause, Cause::Gain | Cause::Spend | Cause::Transfer);
            self.tell_money(account, holds);
        }
        made
    }

    /// A player's game changed its own money: put it to the resources, then make it or refuse
    /// it. Money the game handed out is refused at once when `money_from_game` is off, and
    /// every change when the server keeps no money (`money_enabled` off): no resource is asked.
    pub(crate) fn money_proposed(&self, proposal: Proposal) {
        let settings = self.money_settings();
        let gain_off = proposal.cause == Cause::Gain && settings.from_game == FromGame::Off;
        if !settings.enabled || gain_off {
            let _ = self.settle_money(proposal, Answer::REFUSED);
            return;
        }
        let Some(proposal) = self.of_event(proposal) else {
            return;
        };
        match self.resources.get() {
            Some(service) => {
                if let Err(proposal) = service.money(proposal) {
                    warn!(
                        "money",
                        "too much waits for the resources; a change of money was refused"
                    );
                    let _ = self.settle_money(proposal, Answer::REFUSED);
                }
            }
            None => {
                let _ = self.settle_money(proposal, Answer::SILENT);
            }
        }
    }

    /// The resources gave `answer` to `proposal`: make it, or keep the server's balances and put
    /// them back in the player's game. Money the game handed out that no resource agreed to
    /// counts as `money_from_game` says. The old and the new balances, or why not.
    pub(crate) fn settle_money(
        &self,
        proposal: Proposal,
        answer: Answer,
    ) -> Result<(Balances, Balances), Refusal> {
        let settings = self.money_settings();
        let unasked = proposal.cause == Cause::Gain && !answer.agreed;
        let gain_refused = match settings.from_game {
            FromGame::On | FromGame::Log => false,
            FromGame::Spend => unasked,
            FromGame::Off => proposal.cause == Cause::Gain,
        };
        let made = if !settings.enabled {
            Err(Refusal::Unsupported)
        } else if answer.refused || gain_refused || self.fill_up_over(&proposal) {
            Err(Refusal::Refused)
        } else {
            self.change_money(
                &proposal.account,
                Some(settings.start),
                proposal.change,
                proposal.cause,
            )
        };
        if made.is_ok() && unasked && settings.from_game == FromGame::Log {
            self.say_gain(&proposal);
        }
        if let (Some(gained), Change::Add(_, amount)) = (proposal.event, proposal.change) {
            let player = PlayerId::new(proposal.player);
            self.event_reward_settled(gained.event, player, amount, made.is_ok());
        }
        if let Err(why) = made {
            debug!(
                "money",
                "#{}'s game changed their money ({}): refused ({}); the server's balances stay",
                proposal.player,
                proposal.cause.name(),
                why.word()
            );
            self.show_money(&proposal.account);
        }
        if let Some(fill) = &proposal.fill_up {
            self.fill_up_settled(proposal.player, fill, made.is_ok());
        }
        made
    }

    /// The log says that `proposal`, money the game handed out, counted without a resource
    /// agreeing to it.
    fn say_gain(&self, proposal: &Proposal) {
        let mut decisions = Decisions::default();
        let (player, now) = (PlayerId::new(proposal.player), self.moment().now);
        let rule = (FROM_GAME, Check::Log);
        let detail = || match proposal.change {
            Change::Add(purse, amount) => {
                format!(
                    "their game handed out {} ({})",
                    dollars(amount),
                    purse.name()
                )
            }
            _ => "their game handed out money".to_owned(),
        };
        self.world(|world| world.found(&mut decisions, player, rule, detail, now));
        self.dispatch(decisions);
    }
}
