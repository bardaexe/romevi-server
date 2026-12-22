// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a crowd of players costs in bytes, the same on every run: the number a change to what
//! views carry must quote (`docs/design/SERVER-AUTHORITY.md`, "Measuring bandwidth").
//!
//! The server's own parts, as a sync uses them (`crate::app::sync`): the world takes each game's
//! sync and each player's viewer makes the view, on a clock the test turns 50 ms a step. Each
//! game makes its syncs and reads its views with the game's own delta code
//! ([`romevi_session::Deltas`]), reading each view before its next sync (a round trip under
//! 50 ms). Everyone is within 120 m of everyone, so every view lists every other player. The
//! crowds: everyone walking or running; half of them standing still, reporting exactly the same
//! pose; half standing still with a wobble (a fraction of a millimetre, a hundredth of a
//! degree), as a game's idle animation may report. Bytes are what goes on the wire: the views'
//! datagrams with their headers, and the syncs. Each is measured with still players held back ([`crate::world::motion::IdlePose`])
//! and without (as before it).
//!
//! Run: `cargo test -p romevi-server --lib app::tests::crowd -- --nocapture` (the table is
//! printed; the checks hold in any build).
use std::f32::consts::{PI, TAU};
use std::time::{Duration, Instant};

use romevi_session::state::Sync;
use romevi_session::{Action, Deltas, Gait, Motion, Player, PlayerId, Transform, datagram};

use crate::world::entities::Lifetimes;
use crate::world::motion::IdlePose;
use crate::world::roster::Seat;
use crate::world::views::Viewer;
use crate::world::{Moment, World};

/// The step of the test's clock: a game syncs every 50 ms.
const STEP: Duration = Duration::from_millis(50);
/// Steps before measuring (every view's baselines settle), and steps measured.
const WARM_STEPS: u32 = 20;
const MEASURED_STEPS: u32 = 200;
/// Steps in a second.
const STEPS_PER_SECOND: f64 = 20.0;
/// Where the players stand: within this many metres of the middle.
const CROWD_RADIUS: f32 = 50.0;
/// The circle a moving player goes round, in metres.
const CIRCLE: f32 = 10.0;
/// A walker's and a runner's speed, in metres a second.
const WALKING: f32 = 1.4;
const RUNNING: f32 = 5.0;
/// The most a wobbling player's reported place moves from their spot, in metres, and their
/// heading, in degrees.
const WOBBLE_PLACE: f32 = 0.0005;
const WOBBLE_TURN: f32 = 0.01;
/// The height everyone stands at.
const GROUND: f32 = 30.0;

/// What the players of a crowd do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crowd {
    /// Everyone moves: one in four runs, the others walk.
    Moving,
    /// Half stand still, the same pose every sync; of the others, half run and half walk.
    HalfStill,
    /// Half stand still with a wobble; of the others, half run and half walk.
    HalfWobbling,
}

/// A small generator, so runs repeat.
struct Random(u64);

impl Random {
    /// A number from -1 to 1.
    fn signed(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// One game: its player, what it does, its side of the deltas and the server's viewer.
struct Game {
    id: PlayerId,
    home: [f32; 2],
    angle: f32,
    /// Radians a step round its circle; 0 stands still.
    turn: f32,
    gait: Gait,
    wobbles: bool,
    deltas: Deltas,
    viewer: Viewer,
    sequence: u32,
}

impl Game {
    fn pose(&mut self, random: &mut Random) -> Transform {
        if self.turn == 0.0 {
            let (dx, dy, dh) = if self.wobbles {
                let place = WOBBLE_PLACE;
                (
                    random.signed() * place,
                    random.signed() * place,
                    random.signed() * WOBBLE_TURN,
                )
            } else {
                (0.0, 0.0, 0.0)
            };
            let at = [self.home[0] + dx, self.home[1] + dy, GROUND];
            return Transform::new(at, (self.angle + dh).to_radians()).unwrap();
        }
        self.angle += self.turn;
        let speed = self.turn.abs() * CIRCLE * STEPS_PER_SECOND as f32;
        let at = [
            self.home[0] + CIRCLE * self.angle.cos(),
            self.home[1] + CIRCLE * self.angle.sin(),
            GROUND,
        ];
        let velocity = [-speed * self.angle.sin(), speed * self.angle.cos(), 0.0];
        let heading = self.angle.rem_euclid(TAU) - PI;
        Transform::new(at, heading)
            .unwrap()
            .with_action(Action {
                velocity,
                gait: self.gait,
                flags: 0,
            })
            .unwrap()
    }
}

/// One crowd's numbers.
#[derive(Debug)]
struct Row {
    players: usize,
    crowd: Crowd,
    held_back: bool,
    /// View bytes a player is sent a second, and sync bytes a player sends.
    out_per_player: f64,
    in_per_player: f64,
    /// Players a view lists, its bytes and its datagrams, on average.
    listed: f64,
    view_bytes: f64,
    parts: f64,
}

fn crowd(players: usize, crowd: Crowd, held_back: bool) -> Row {
    let start = Instant::now();
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut world: World<()> = World::new();
    let mut games = Vec::new();
    for n in 0..players {
        let id = PlayerId::new(n as u64 + 1);
        world.players.insert(
            id,
            Player {
                id,
                name: format!("crowd {n}"),
                motion: None::<Motion>,
            },
        );
        let mut seat = Seat::new((), n as u64 + 1, start);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
        let (angle, reach) = (random.signed() * PI, random.signed().abs());
        let still = crowd != Crowd::Moving && n % 2 == 0;
        let running = n % 4 == 1;
        let (speed, gait) = if running {
            (RUNNING, Gait::Run)
        } else {
            (WALKING, Gait::Walk)
        };
        games.push(Game {
            id,
            home: [
                CROWD_RADIUS * reach * angle.cos(),
                CROWD_RADIUS * reach * angle.sin(),
            ],
            angle: n as f32,
            turn: if still {
                0.0
            } else {
                speed / CIRCLE / STEPS_PER_SECOND as f32
            },
            gait: if still { Gait::Still } else { gait },
            wobbles: still && crowd == Crowd::HalfWobbling,
            deltas: Deltas::default(),
            viewer: Viewer::default(),
            sequence: 0,
        });
    }
    let (mut sent, mut received, mut listed, mut parts) = (0usize, 0usize, 0usize, 0usize);
    for step in 0..WARM_STEPS + MEASURED_STEPS {
        let moment = Moment {
            now: start + STEP * step,
            clock: step * STEP.as_millis() as u32,
            requires_spawn: false,
        };
        for game in &mut games {
            game.sequence += 1;
            let pose = game.pose(&mut random);
            let bytes = game
                .deltas
                .sync(world.world_epoch, game.sequence, Some(pose), &[]);
            let sync: Sync = game.viewer.read(&bytes).unwrap();
            let synced = world
                .take_sync(
                    game.id,
                    &sync,
                    moment,
                    Default::default(),
                    Lifetimes::default,
                )
                .unwrap();
            if !held_back {
                // As before: every view shows each player's newest pose.
                world.seats.get_mut(&game.id).unwrap().idle = IdlePose::default();
            }
            let view = synced.view;
            let answer = game.viewer.view_of(
                view.at,
                (&view.others, &view.candidates),
                view.header,
                sync.ack,
            );
            let update = game.deltas.view(&answer).unwrap();
            let mut datagrams = datagram::Answer::default();
            datagrams
                .write(datagram::MOTION, game.sequence, &answer)
                .unwrap();
            if step >= WARM_STEPS {
                sent += datagrams.parts().map(<[u8]>::len).sum::<usize>();
                received += bytes.len() + datagram::HEADER;
                listed += update.players.len();
                parts += datagrams.parts().count();
            }
        }
    }
    let views = (players as u32 * MEASURED_STEPS) as f64;
    let seconds = f64::from(MEASURED_STEPS) / STEPS_PER_SECOND;
    Row {
        players,
        crowd,
        held_back,
        out_per_player: sent as f64 / seconds / players as f64,
        in_per_player: received as f64 / seconds / players as f64,
        listed: listed as f64 / views,
        view_bytes: sent as f64 / views,
        parts: parts as f64 / views,
    }
}

#[test]
fn a_crowd_s_bytes_per_player() {
    println!(
        "players crowd         still held  out B/s/player  in B/s/player  listed/view  B/view  datagrams/view"
    );
    let mut rows = Vec::new();
    for players in [8, 32, 64] {
        for crowd_kind in [Crowd::Moving, Crowd::HalfStill, Crowd::HalfWobbling] {
            for held_back in [false, true] {
                let row = crowd(players, crowd_kind, held_back);
                println!(
                    "{:>7} {:<13} {:<10} {:>14.0} {:>14.0} {:>12.1} {:>7.0} {:>15.2}",
                    row.players,
                    format!("{:?}", row.crowd),
                    if row.held_back { "yes" } else { "no" },
                    row.out_per_player,
                    row.in_per_player,
                    row.listed,
                    row.view_bytes,
                    row.parts,
                );
                rows.push(row);
            }
        }
    }
    let of = |players: usize, crowd_kind: Crowd, held_back: bool| {
        rows.iter()
            .find(|row| {
                row.players == players && row.crowd == crowd_kind && row.held_back == held_back
            })
            .unwrap()
    };
    for players in [8, 32, 64] {
        // Everyone sees everyone.
        assert!((of(players, Crowd::Moving, true).listed - (players - 1) as f64).abs() < 1e-9);
        // Moving players and exactly still ones are not changed by holding back.
        for crowd_kind in [Crowd::Moving, Crowd::HalfStill] {
            let (before, after) = (
                of(players, crowd_kind, false),
                of(players, crowd_kind, true),
            );
            assert_eq!(before.out_per_player, after.out_per_player);
        }
        // A still player costs less than a moving one either way...
        assert!(
            of(players, Crowd::HalfStill, true).out_per_player
                < of(players, Crowd::Moving, true).out_per_player
        );
        // ...and a wobbling one, held back, nearly as little as one exactly still.
        let wobbling = of(players, Crowd::HalfWobbling, true).out_per_player;
        let before = of(players, Crowd::HalfWobbling, false).out_per_player;
        assert!(wobbling < before, "{wobbling} against {before}");
    }
}
