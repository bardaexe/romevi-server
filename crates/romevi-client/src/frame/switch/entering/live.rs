// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The stages of a join from single player as the game carries them out ([`Steps`]).

use std::time::Instant;

use romevi_game::{saves, script, story};

use crate::frame::away::words;
use crate::game::Game;
use crate::pages::card::{self, Answer};
use crate::platform::launcher::SwitchTo;
use crate::platform::session::{self, Session, Status};
use crate::platform::{host, join, target};

use super::super::still::Still;
use super::super::weapons::Weapons;
use super::super::{cover, player, poll};
use super::machine::{Fact, Stage, Steps, Why};
use super::ready::{self, Control, Now};

pub(super) struct Live<'a> {
    pub(super) game: &'a Game<'a>,
    pub(super) control: &'a mut Control,
    pub(super) asked: &'a mut Now,
    pub(super) still: &'a mut Still,
    /// The next server, by name.
    pub(super) name: &'a str,
    pub(super) weapons: &'a mut Weapons,
}

impl Steps for Live<'_> {
    fn begin(&mut self, stage: Stage, to: &SwitchTo) {
        tracing::info!("join in place: {}", stage.name());
        match stage {
            Stage::Ready => {}
            Stage::Cover => {
                self.still.hold(self.game);
                cover::raise_behind(self.game, cover::entering(&to.name));
            }
            Stage::Join => {
                target::switch_to(target::of_switch(to));
                let generation = session::replace(Session::start());
                tracing::info!("join in place: session {generation} joins {}", to.name);
            }
            Stage::Story => {
                self.still.let_go(self.game);
                end_the_story(self.game);
            }
            Stage::Arrive => crate::frame::join_hold::arm_for_switch(Instant::now()),
        }
    }

    fn fact(&mut self, stage: Stage) -> Fact {
        match stage {
            Stage::Ready => self.ready(Instant::now()),
            Stage::Cover => {
                cover::hand_over(self.game);
                done_if(cover::is_up(self.game) && saves::proven(self.game.image()).is_ok())
            }
            Stage::Join => self.joined(),
            Stage::Story => done_if(self.weapons.step(self.game, Instant::now())),
            Stage::Arrive => arrived(),
        }
    }

    fn late(&mut self, stage: Stage) -> Why {
        match stage {
            Stage::Ready => {
                tracing::info!("join in place: the game said {:?}", self.asked);
                Why::Player(self.asked.words().into())
            }
            Stage::Cover => Why::Game(
                saves::proven(self.game.image())
                    .err()
                    .unwrap_or("the game's loading screen did not come")
                    .into(),
            ),
            Stage::Join => Why::Player("The server did not answer in time.".into()),
            Stage::Story | Stage::Arrive => {
                Why::Game(format!("not done within {} s", stage.limit().as_secs()))
            }
        }
    }

    fn tell(&mut self, id: u64, stage: &'static str) {
        poll::tell(id, stage, None);
    }
}

impl Live<'_> {
    /// Whether the player is in control, behind the whole cover; one who has to wait for that can give the
    /// join up.
    fn ready(&mut self, now: Instant) -> Fact {
        // SAFETY: the frame's first step, inside the framework's script scope; the natives were verified
        // before anything was placed.
        let asked = unsafe { Now::ask(self.game) };
        let missing = asked.missing();
        if missing != self.asked.missing() {
            tracing::info!("join in place: in the way: {}", missing.join(", "));
        }
        *self.asked = asked;
        if card::answer() == Some(Answer::Cancel) {
            return Fact::Failed(Why::Cancelled);
        }
        let long = self.control.takes_long(now);
        if let Some(why) = self.asked.waits_for() {
            ready::close_menus();
            if long {
                cover::draw_bare();
                card::show(words::waiting(self.name, why));
            } else {
                cover::text(cover::waiting(self.name, why));
            }
        }
        let steady = self.control.steady(self.asked, now);
        if steady {
            card::hide();
        }
        done_if(steady)
    }

    /// The server let the player in, and right now no save of the story can be written: only then does the
    /// next stage touch it.
    fn joined(&self) -> Fact {
        match session::current().map(|session| session.status()) {
            Some(Status::Offline(reason)) => Fact::Failed(Why::Player(reason)),
            _ if crate::pages::notice::holding() => Fact::Held,
            Some(Status::Online { .. }) => match saves::proven(self.game.image()) {
                Ok(()) => Fact::Done,
                Err(why) => Fact::Failed(Why::Game(why.into())),
            },
            _ => Fact::Waiting,
        }
    }
}

/// The point of no return: from the rest of this frame on the story is ended and kept ended (free roam),
/// and the player's own ped and the screen are made plain, as after another server.
fn end_the_story(game: &Game) {
    let scripts: Vec<String> = script::threads(game.image())
        .iter()
        .filter(|thread| thread.kind == script::Kind::Program)
        .map(|thread| format!("{:08X}", thread.hash))
        .collect();
    tracing::info!(
        "join in place: no save of the story can be written; the story ends here (its scripts: {})",
        scripts.join(" ")
    );
    host::join_here();
    join::begin_under_the_cover();
    story::leave_alone(false);
    crate::combat::hits::turn_on();
    player::leave(game);
    player::screen(game);
    crate::world::spawn::parked::park(game);
}

/// The spawn landed and the cover came down; never with an asset of the game's own where the server has
/// another.
fn arrived() -> Fact {
    if let Some(Status::Offline(reason)) = session::current().map(|session| session.status()) {
        return Fact::Failed(Why::Game(reason));
    }
    if crate::assets::needs_a_restart() {
        return Fact::Failed(Why::Game(
            "the game has loaded something the server replaces".into(),
        ));
    }
    done_if(crate::frame::join_hold::released())
}

fn done_if(done: bool) -> Fact {
    if done { Fact::Done } else { Fact::Waiting }
}
