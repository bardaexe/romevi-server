// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One simulated game: a seat, its place on its way, the car or pedestrian it simulates, sent
//! at the game's own pace whether or not the server answers.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use romevi_link::{Connection, Listener};
use romevi_session::datagram::{self, Lane, MOTION, voice};
use romevi_session::entity::{Body, EntityId, Kind as EntityKind, PackedBody, Report, Shared};
use romevi_session::order::Spawned;
use romevi_session::packet::{ToClient, ToServer};
use romevi_session::{
    Action, DRIVER, Deltas, Error, Gait, Order, PlayerId, Pushed, Ride, Transform, Update, action,
};

use super::paths::{Moves, Spot, Way};
use super::record::{Counts, Kind, Received, Record, Sent, Subject, Watcher};

/// The bytes of one frame of speech: what 40 ms of Opus at the game's rate take.
const SPEECH: usize = 120;
/// The bytes of the time at the start of a frame.
const STAMP: usize = 8;

/// What a bot is for.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub moves: Moves,
    /// Its own pose, and what it simulates, are held against what others receive.
    pub noted: bool,
    /// It keeps every view it receives.
    pub watches: bool,
}

pub struct Player {
    connection: Connection,
    quic: romevi_quic::Connection,
    pushes: Listener,
    lane: Lane,
    deltas: Deltas,
    part: Part,
    way: Way,
    sequence: u32,
    /// The car and seat it sits in, and how often it was given one.
    seated: Option<(EntityId, i8)>,
    seats_taken: usize,
    /// What its newest view has of the entities.
    known: BTreeMap<EntityId, Shared>,
    /// When each update still unanswered was sent.
    asked: HashMap<u32, f64>,
    unread: u64,
    spoken: u32,
    /// The newest frame heard of each speaker.
    heard: HashMap<u64, u32>,
    pub counts: Counts,
    views: Vec<Received>,
}

impl Player {
    pub fn enter(
        mut connection: Connection,
        quic: romevi_quic::Connection,
        part: Part,
        from: [f32; 3],
    ) -> Result<Self, Error> {
        connection.report_loaded(0)?;
        let pushes = connection.listen()?;
        Ok(Self {
            connection,
            quic,
            pushes,
            lane: Lane::new(Instant::now()),
            deltas: Deltas::default(),
            part,
            way: Way {
                moves: part.moves,
                from,
                since: 0.0,
            },
            sequence: 0,
            seated: None,
            seats_taken: 0,
            known: BTreeMap::new(),
            asked: HashMap::new(),
            unread: 0,
            spoken: 0,
            heard: HashMap::new(),
            counts: Counts::default(),
            views: Vec::new(),
        })
    }

    fn id(&self) -> PlayerId {
        self.connection.player_id
    }

    /// What this bot leaves to judge, when it watched.
    pub fn leave(&mut self) -> Option<Watcher> {
        let kept_one_car = self.seated.filter(|_| self.seats_taken == 1);
        self.part.watches.then(|| Watcher {
            id: self.id(),
            car: kept_one_car.map(|(car, _)| car),
            views: std::mem::take(&mut self.views),
        })
    }

    /// The orders pushed since the last turn, carried out.
    fn orders(&mut self, ms: f64) -> Result<(), Error> {
        while let Some(pushed) = self.pushes.take() {
            let packets = match pushed {
                Pushed::Packets(packets) => packets,
                Pushed::Closed(error) => return Err(error),
            };
            for packet in packets {
                if let ToClient::Order(order) = packet {
                    self.ordered(order, ms)?;
                }
            }
        }
        Ok(())
    }

    fn ordered(&mut self, order: Order, ms: f64) -> Result<(), Error> {
        match order {
            Order::Spawn(spawn) => {
                self.set_out([spawn.x as f32, spawn.y as f32, spawn.z as f32], ms);
                let token = spawn.token.clone();
                self.connection
                    .push(&ToServer::Spawned(Spawned { token }))?;
            }
            Order::Teleport(teleport) => self.set_out(teleport.position, ms),
            Order::SeatOrder(order) => {
                let was = self.seated;
                self.seated = EntityId::new(u64::from(order.entity)).zip(order.seat);
                self.seats_taken += usize::from(self.seated.is_some());
                // Out of the car: on from where it is.
                if let (Some((car, _)), None) = (was, self.seated)
                    && let Some(at) = self.known.get(&car).map(|shared| shared.body.position)
                {
                    self.set_out(at, ms);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn set_out(&mut self, from: [f32; 3], ms: f64) {
        self.way.from = from;
        self.way.since = ms;
        self.seated = None;
    }

    /// The entities this game simulates, each where its way has it at `ms`.
    fn simulated(&self, record: &Record, ms: f64) -> Vec<(Report, Moves, Spot)> {
        let me = Some(self.id());
        let mine = self.known.values().filter(|shared| shared.simulator == me);
        mine.filter_map(|shared| {
            let driven = shared.seats.iter().any(|(seat, _)| *seat == DRIVER);
            let moves = match shared.kind {
                EntityKind::Vehicle if driven => Moves::Drives,
                EntityKind::Ped => Moves::Walks,
                // A car stands until someone drives it.
                EntityKind::Vehicle | EntityKind::Object => return None,
            };
            let way = record.way(shared.id, moves, shared.body.position, ms);
            let spot = way.at(ms);
            let mut body = Body::at(spot.at, spot.heading.to_degrees());
            body.velocity = spot.velocity;
            (body.engine, body.body) = (shared.body.engine, shared.body.body);
            let report = Report {
                id: shared.id,
                generation: shared.generation,
                body: PackedBody::pack(&body).ok()?,
            };
            Some((report, moves, spot))
        })
        .collect()
    }

    /// Where the car it sits in is at `ms`, and its ride there.
    fn riding(&self, record: &Record, ms: f64) -> Option<(Spot, Ride)> {
        let (car, seat) = self.seated?;
        let shared = self.known.get(&car)?;
        let standing = Spot {
            at: shared.body.position,
            heading: shared.body.heading().to_radians(),
            velocity: [0.0; 3],
        };
        let spot = record.known_way(car).map_or(standing, |way| way.at(ms));
        let ride = Ride {
            model: shared.model,
            seat,
            position: spot.at,
            rotation: [0.0, 0.0, spot.heading.to_degrees()],
            velocity: spot.velocity,
        };
        Some((spot, ride))
    }

    /// The pose this game samples at `ms`.
    fn pose(&self, record: &Record, ms: f64) -> Option<Transform> {
        let (spot, ride) = match self.riding(record, ms) {
            Some((spot, ride)) => (spot, Some(ride)),
            None => (self.way.at(ms), None),
        };
        let (gait, flags) = match ride {
            Some(_) => (Gait::Still, action::IN_VEHICLE),
            None => (Gait::of_velocity(spot.velocity), 0),
        };
        let doing = Action {
            velocity: spot.velocity,
            gait,
            flags,
        };
        Transform::new(spot.at, spot.heading)
            .and_then(|pose| pose.with_action(doing))
            .and_then(|pose| pose.with_ride(ride))
            .ok()
    }

    /// One update sent at `now` (`ms` on the tool's clock); nothing is waited for.
    pub fn send(
        &mut self,
        record: &Record,
        (now, ms): (Instant, f64),
        counted: bool,
    ) -> Result<(), Error> {
        self.orders(ms)?;
        let simulated = self.simulated(record, ms);
        let reports: Vec<Report> = simulated.iter().map(|(report, ..)| *report).collect();
        let pose = self.pose(record, ms);
        self.sequence += 1;
        let bytes = self.deltas.sync(0, self.sequence, pose, &reports);
        let Some((number, datagram)) = self.lane.outgoing(MOTION, &bytes, now)? else {
            return Ok(());
        };
        self.quic.send_datagram(&datagram)?;
        self.lane.sent(MOTION, number, true, now);
        if !counted {
            return Ok(());
        }
        self.counts.syncs += 1;
        self.asked.insert(number, ms);
        if self.part.noted {
            self.note(record, &simulated, pose, ms);
        }
        Ok(())
    }

    /// Keeps where what others watch of this bot was sent as being.
    fn note(
        &self,
        record: &Record,
        simulated: &[(Report, Moves, Spot)],
        pose: Option<Transform>,
        ms: f64,
    ) {
        for (report, moves, spot) in simulated {
            let kind = match moves {
                Moves::Drives if self.seats_taken > 1 => Kind::CarSwapped,
                Moves::Drives => Kind::CarOutside,
                Moves::Walks | Moves::Runs => Kind::Pedestrian,
            };
            record.note(Subject::Entity(report.id), kind, Sent { ms, at: spot.at });
        }
        if let (None, Some(pose)) = (self.seated, pose) {
            let kind = match self.part.moves {
                Moves::Runs => Kind::Runner,
                Moves::Walks | Moves::Drives => Kind::Walker,
            };
            let at = pose.position();
            record.note(Subject::Player(self.id()), kind, Sent { ms, at });
        }
    }

    /// One frame of speech, stamped with when it was sent.
    pub fn speak(&mut self, ms: f64, counted: bool) -> Result<(), Error> {
        self.spoken += 1;
        let mut speech = [0u8; SPEECH];
        speech[..STAMP].copy_from_slice(&ms.to_le_bytes());
        let datagram = voice::speak(self.spoken, &speech)?;
        self.quic.send_datagram(&datagram)?;
        self.counts.voice.sent += u64::from(counted);
        Ok(())
    }

    /// A datagram that arrived at `now` (`ms` on the tool's clock).
    pub fn arrived(
        &mut self,
        bytes: &[u8],
        (now, ms): (Instant, f64),
        counted: bool,
    ) -> Result<(), Error> {
        if voice::is_voice(bytes) {
            self.hear(bytes, ms, counted);
            return Ok(());
        }
        let number = datagram::decode(bytes).ok().map(|packet| packet.sequence);
        self.lane.incoming(bytes, now)?;
        let before = self.unread;
        let updates = self.deltas.read_all(self.lane.take(), &mut self.unread);
        if counted {
            self.counts.unread += self.unread - before;
        }
        for update in updates {
            self.viewed(update, number, ms, counted);
        }
        Ok(())
    }

    fn viewed(&mut self, update: Update, number: Option<u32>, ms: f64, counted: bool) {
        let entities = update.entities.iter();
        self.known = entities.map(|shared| (shared.id, shared.clone())).collect();
        if !counted {
            return;
        }
        self.counts.views += 1;
        if let Some(sent) = number.and_then(|number| self.asked.remove(&number)) {
            self.counts.waits.push((ms - sent) as f32);
        }
        if self.part.watches {
            self.views.push(Received { ms, update });
        }
    }

    fn hear(&mut self, bytes: &[u8], ms: f64, counted: bool) {
        let Ok(frame) = voice::relayed(bytes) else {
            return;
        };
        let last = self.heard.entry(frame.speaker).or_default();
        let late = frame.sequence <= *last;
        *last = (*last).max(frame.sequence);
        if let (true, Some(sent)) = (counted, frame.speech.first_chunk::<STAMP>()) {
            let voice = &mut self.counts.voice;
            voice.heard += 1;
            voice.disordered += u64::from(late);
            voice.ages.push((ms - f64::from_le_bytes(*sent)) as f32);
        }
    }
}
