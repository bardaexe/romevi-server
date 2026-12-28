// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The switch's stages as the game carries them out ([`Steps`]): what each begins with, and the
//! fact each waits for.

use std::time::Instant;

use crate::game::Game;
use crate::platform::launcher::SwitchTo;
use crate::platform::session::{self, Session, Status};

use super::machine::{Fact, Stage, Steps};
use super::still::Still;
use super::{cover, inventory, poll};

/// The stages as the game carries them out.
pub(super) struct Live<'a> {
    pub(super) game: &'a Game<'a>,
    pub(super) owner: u32,
    pub(super) old: &'a mut Option<Session>,
    pub(super) recycled: &'a mut Option<u32>,
    pub(super) still: &'a mut Still,
}

impl Steps for Live<'_> {
    fn begin(&mut self, stage: Stage, to: &SwitchTo) {
        tracing::info!("switch: {}", stage.name());
        match stage {
            Stage::Cover => {
                self.still.hold(self.game);
                cover::raise(self.game, cover::joining(&to.name));
            }
            Stage::Leave => {
                *self.old = session::take();
                if let Some(old) = self.old.as_ref() {
                    old.leave_for_another();
                }
            }
            Stage::Resources => resources(self.game),
            Stage::World => {
                self.still.let_go(self.game);
                inventory::PARTS
                    .iter()
                    .for_each(|part| (part.leave)(self.game));
            }
            Stage::Pages => {}
            Stage::Recycle => {
                *self.recycled = Some(self.owner);
                crate::platform::recycle::ask();
            }
            Stage::Census => {}
            Stage::Join => {
                crate::platform::target::switch_to(crate::platform::target::of_switch(to));
                crate::world::spawn::parked::park(self.game);
                let generation = session::replace(Session::start());
                tracing::info!("switch: session {generation} joins {}", to.name);
            }
            Stage::Arrive => crate::frame::join_hold::arm_for_switch(Instant::now()),
        }
    }

    fn fact(&mut self, stage: Stage, _to: &SwitchTo) -> Fact {
        match stage {
            Stage::Cover => done_if(cover::is_up(self.game)),
            Stage::Leave => done_if(self.old.as_ref().is_none_or(Session::has_ended)),
            Stage::Resources => {
                done_if(!crate::ingame::scripts::running() && !crate::pages::dui::any())
            }
            Stage::World => {
                inventory::give_back(self.game);
                done_if(!crate::world::registry::any() && !inventory::giving_back())
            }
            Stage::Pages => Fact::Done,
            Stage::Recycle => done_if(*self.recycled != Some(self.owner)),
            Stage::Census => census(),
            Stage::Join => joined(),
            Stage::Arrive => match offline() {
                Some(reason) => Fact::Refused(reason),
                None => done_if(crate::frame::join_hold::released()),
            },
        }
    }

    fn tell(&mut self, id: u64, stage: &'static str, reason: Option<String>) {
        poll::tell(id, stage, reason);
    }

    fn failed(&mut self, to: &SwitchTo) {
        cover::text(cover::restarting(&to.name));
    }
}

fn done_if(done: bool) -> Fact {
    if done { Fact::Done } else { Fact::Waiting }
}

/// The resources' side: the runtime starts over (closed, its fades taken back), the mailbox and
/// the native requests cleared, the handles it was given forgotten, the pages in the world gone.
fn resources(game: &Game) {
    crate::ingame::mailbox::reconnected();
    crate::natives::requests::clear();
    crate::game::natives::forget_handles();
    // SAFETY: the switch runs first in the frame, inside the framework's script scope on the
    // game's main thread (`frame/schedule.rs`).
    unsafe { crate::ingame::scripts::tick(game.image(), None) };
    crate::pages::dui::clear();
}

/// The census: what is left of the old server, logged; any left fails the switch.
fn census() -> Fact {
    let holding = inventory::holding();
    if holding.is_empty() {
        tracing::info!("switch: census: nothing of the old server is left");
        return Fact::Done;
    }
    let left = holding.join(", ");
    tracing::warn!("switch: census: still held: {left}");
    Fact::Failed(format!("still held: {left}"))
}

/// The new session's status: on the server, refused, or held by a resource of the server.
fn joined() -> Fact {
    match offline() {
        Some(reason) => Fact::Refused(reason),
        None if crate::pages::notice::holding() => Fact::Held,
        None => done_if(
            session::current()
                .is_some_and(|session| matches!(session.status(), Status::Online { .. })),
        ),
    }
}

/// Why the new session went offline, if it did.
fn offline() -> Option<String> {
    match session::current()?.status() {
        Status::Offline(reason) => Some(reason),
        _ => None,
    }
}
