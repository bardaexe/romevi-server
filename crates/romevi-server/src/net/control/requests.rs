// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The requests of a control stream whose seat it holds.
use crate::world::budgets::for_resources;
use crate::world::departures::Took;
use crate::world::fights::Claim;
use crate::world::rules::vehicles::fuel::Reading;
use crate::world::vehicles::Pending;
use crate::{
    app::{Hub, Lobby, Requester},
    net::{
        connection::{keep_gap, refusal},
        control::Member,
    },
};
use romevi_quic::Close;
use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;
use romevi_session::{Duplex, Error, FREE_ROAM, MODE, PLAYER_ROLE, PlayerId, Wire};
use std::{sync::atomic::Ordering, time::Instant};

/// Whether `line` says anywhere that it is a sign-in to the console.
fn names_sign_in(line: &[u8]) -> bool {
    const KIND: &[u8] = b"console.signIn";
    line.windows(KIND.len()).any(|part| part == KIND)
}

impl Hub {
    /// The requests of a control stream whose seat `member` holds.
    pub(crate) fn serve_requests<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        member: &Member<'_>,
    ) -> Result<(), Error> {
        let mut last = Instant::now();
        loop {
            let frame = wire.read_next()?;
            if let Some(removed) = self.removals.take(member.connection) {
                return wire.write(&refusal(&removed));
            }
            keep_gap(&mut last);
            let began = Instant::now();
            if self.requires_launcher() {
                let live = {
                    let lobby = self.lobby.lock().map_err(|_| Error::Launcher)?;
                    lobby
                        .seats
                        .get(&member.id)
                        .is_some_and(|seat| self.lease_live(seat))
                };
                if !live {
                    wire.write("ERROR launcher")?;
                    self.hang_up(member.connection, Close::Launcher);
                    return Ok(());
                }
            }
            if !self.holds_seat(member.id, member.connection) {
                return Ok(());
            }
            if frame.split_whitespace().next() == Some("PUSH") {
                if !self.take_push(wire, member, &frame)? {
                    return Ok(());
                }
                continue;
            }
            let answer = self.request(member, &frame);
            self.load.requests.worked(began, Instant::now());
            // An answer may be the roster (`POLL`), the one frame longer than `FRAME_LIMIT`.
            wire.write_within(
                &answer.unwrap_or_else(|error| refusal(&error)),
                romevi_session::ROSTER_LIMIT,
            )?;
        }
    }

    /// `PUSH <length>` and its bytes, answered. False when the stream must end (what follows the
    /// frame cannot be read as frames).
    pub(crate) fn take_push<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        member: &Member<'_>,
        frame: &str,
    ) -> Result<bool, Error> {
        let mut fields = frame.split_whitespace().skip(1);
        let length = fields.next().and_then(|field| field.parse::<usize>().ok());
        let Some(length) =
            length.filter(|length| (1..=romevi_session::packet::MAX_PACKET).contains(length))
        else {
            wire.write("ERROR bad-frame")?;
            return Ok(false);
        };
        if fields.next().is_some() {
            wire.write("ERROR bad-frame")?;
            return Ok(false);
        }
        let packet = wire.read_bytes(length)?;
        let asking = Requester {
            id: member.id,
            connection: member.connection,
        };
        let began = Instant::now();
        let taken = self.take_packets(&asking, &packet);
        self.load.requests.worked(began, Instant::now());
        match taken {
            Ok(()) => wire.write("OK")?,
            Err(error) => wire.write(&refusal(&error))?,
        }
        Ok(true)
    }

    /// The packets of one `PUSH`, one a line: the server's own one after the other, then the
    /// resources' together. Each is read, counted against its rate and answered for by itself: one
    /// that is refused or cannot be read takes none of the others along. The answer is the first
    /// refusal.
    pub(crate) fn take_packets(&self, asking: &Requester, bytes: &[u8]) -> Result<(), Error> {
        let mut answer = Ok(());
        let mut theirs: Vec<&[u8]> = Vec::new();
        for line in romevi_session::packet::lines(bytes) {
            // What was typed into the console's field is for the server alone, the anti-cheat
            // not included.
            let mut shown = Some(line);
            let handled = match ToServer::decode(line) {
                Ok(packet @ ToServer::ConsoleSignIn { .. }) => {
                    shown = None;
                    self.own_packet(asking, packet).unwrap_or(Ok(()))
                }
                Ok(packet) if for_resources(&packet) => {
                    theirs.push(line);
                    continue;
                }
                Ok(packet) => self.own_packet(asking, packet).unwrap_or_else(|| {
                    self.unread(asking.id, line);
                    Ok(())
                }),
                Err(error) => {
                    // A sign-in that cannot be read holds what was typed all the same.
                    shown = shown.filter(|line| !names_sign_in(line));
                    self.unread(asking.id, line);
                    Err(error)
                }
            };
            self.observe_packet(asking.id, shown, (line.len(), &handled));
            answer = answer.and(handled);
        }
        if theirs.is_empty() {
            return answer;
        }
        let theirs = theirs.join(&b'\n');
        let length = theirs.len();
        let handled = match self.resources.get() {
            Some(service) => service.push(asking.id, asking.connection, theirs),
            None => Err(Error::Resource),
        };
        // The resources' packets are told by what they are, never by what they say.
        self.observe_packet(asking.id, None, (length, &handled));
        answer.and(handled)
    }

    /// What a game says about the field for the RCON password.
    fn console_packet(&self, asking: &Requester, packet: &ToServer) {
        match packet {
            ToServer::ConsoleSupport { shows } => self.console_support(asking, *shows),
            ToServer::ConsoleSignIn { ask, password } => {
                self.console_sign_in(asking, ask, password);
            }
            _ => {}
        }
    }

    /// Say that a message of `player`'s game was not understood, or that nothing took it.
    fn unread(&self, player: PlayerId, line: &[u8]) {
        let (kind, now) = (romevi_session::packet::kind(line), self.moment().now);
        if let Some(finding) = self.world(|world| world.unread(player, &kind, now)) {
            warn!("player", "{finding}");
        }
    }

    /// Whether the connection numbered `connection` still holds `id`'s seat.
    pub(crate) fn holds_seat(&self, id: PlayerId, connection: u64) -> bool {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .seats
            .get(&id)
            .is_some_and(|seat| seat.connection == connection)
    }

    /// One control-stream request of `member`.
    pub(crate) fn request(&self, member: &Member<'_>, frame: &str) -> Result<String, Error> {
        self.request_for(
            &Requester {
                id: member.id,
                connection: member.connection,
            },
            frame,
        )
    }

    /// Whether `asking`'s connection still acts for its seat: it holds it, the seat has not
    /// ended, and (when required) its lease is live.
    pub(crate) fn acts_for(&self, asking: &Requester) -> Result<(), Error> {
        let lobby = self.lobby.lock().map_err(|_| Error::Key)?;
        let seat = lobby
            .seats
            .get(&asking.id)
            .filter(|seat| seat.connection == asking.connection && seat.left.is_none())
            .ok_or(Error::Key)?;
        if self.requires_launcher() && !self.lease_live(seat) {
            return Err(Error::Launcher);
        }
        Ok(())
    }

    /// One control-stream request: the answer line.
    pub(crate) fn request_for(&self, asking: &Requester, frame: &str) -> Result<String, Error> {
        self.acts_for(asking)?;
        let mut fields = frame.split_whitespace();
        let first = fields.next();
        if first == Some("RESOURCES") {
            return match self.resources.get() {
                Some(service) => service.frame(asking.id, asking.connection, frame),
                None => romevi_session::resource::parse_request(frame)
                    .map(|start| romevi_session::resource::answer(&[], start)),
            };
        }
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        match first {
            Some("POLL") if fields.next().is_none() => Ok(self.encode_state(&lobby)),
            Some("LOADED") => {
                let epoch: u64 = fields
                    .next()
                    .and_then(|field| field.parse().ok())
                    .ok_or(Error::BadFrame)?;
                if fields.next() != Some(FREE_ROAM) {
                    debug!(
                        "player",
                        "player {} reported its world without free roam",
                        asking.id.get()
                    );
                    return Err(Error::Story);
                }
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                // A report for an older world changes nothing.
                if epoch == lobby.world_epoch {
                    let name = lobby.name(asking.id);
                    if let Some(seat) = lobby.seats.get_mut(&asking.id) {
                        if seat.loaded.is_none() {
                            info!(
                                "player",
                                "{name} (player {}) is in free roam, after {}",
                                asking.id.get(),
                                Took(seat.waiting.elapsed())
                            );
                        }
                        seat.loaded = Some(epoch);
                    }
                    lobby.seat_changed();
                }
                Ok("OK".to_owned())
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// The roster: who is on the server.
    pub(crate) fn state(&self, viewer: Option<PlayerId>) -> Result<String, Error> {
        // Everyone reads the same roster; what differs per player travels in views.
        let _ = viewer;
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.encode_state(&lobby))
    }

    /// `STATE <mode> <revision> <world epoch> <capacity>` and ` <id>:<role>:<name>` for every
    /// player, in id order, seats in grace included.
    pub(crate) fn encode_state(&self, lobby: &Lobby) -> String {
        use std::fmt::Write as _;
        let mut line = format!(
            "STATE {MODE} {} {} {}",
            lobby.revision,
            lobby.world_epoch,
            self.capacity.load(Ordering::Acquire)
        );
        for player in lobby.players.values() {
            let _ = write!(line, " {}:{PLAYER_ROLE}:{}", player.id.get(), player.name);
        }
        line
    }

    /// A packet that is the server's own (a shot, a vehicle's, a blast claim, the game's own
    /// money), handled: none when nothing here takes it.
    pub(crate) fn own_packet(
        &self,
        member: &Requester,
        packet: ToServer,
    ) -> Option<Result<(), Error>> {
        if !self.within_budget(member.id, &packet) {
            return Some(Ok(()));
        }
        Some(match packet {
            claim @ (ToServer::Explosion(_)
            | ToServer::Projectile(_)
            | ToServer::Fire(_)
            | ToServer::Burning { .. }
            | ToServer::Hooks { .. }) => {
                let timing = self.blast_timing();
                let judged = self.world(|world| world.blast_claim(member, &claim, timing))?;
                return Some(judged.map(|decisions| self.dispatch(decisions)));
            }
            packet @ ToServer::Shot { .. } => self.shot_packet(member, packet),
            packet @ (ToServer::Propose { .. }
            | ToServer::Seat { .. }
            | ToServer::Radio { .. }
            | ToServer::Plate { .. }
            | ToServer::Condition { .. }
            | ToServer::Alarm { .. }
            | ToServer::FilledUp { .. }
            | ToServer::Fuel { .. }
            | ToServer::Dirt { .. }) => self.vehicle_packet(member, packet),
            ToServer::Leave { entity } => self.decide(|world| world.left_vehicle(member, entity)),
            packet @ (ToServer::Sit { .. } | ToServer::Aim { .. }) => {
                self.player_packet(member, packet)
            }
            packet @ (ToServer::TaskEnded { .. }
            | ToServer::RideSeat { .. }
            | ToServer::PedSupport(_)) => self.ped_packet(member, packet),
            ToServer::Take { entity } => self.take_pickup(member, entity),
            ToServer::Lost { entity } => self.lost_packet(member, entity),
            ToServer::Street { entities } => self.propose_street(member, &entities),
            ToServer::Appearance { entities } => {
                self.decide(|world| world.street_appearance(member, &entities))
            }
            packet @ (ToServer::AmmoType { .. }
            | ToServer::AmmoGained { .. }
            | ToServer::AmmoReport { .. }) => {
                let moment = self.moment();
                self.decide(|world| world.ammo_said(member, &packet, moment))
            }
            ToServer::MoneyMoved { cash, bank } => {
                self.game_money(member, cash, bank);
                Ok(())
            }
            ToServer::EventReport(report) => self.event_report(member, &report),
            packet @ (ToServer::ConsoleSupport { .. } | ToServer::ConsoleSignIn { .. }) => {
                self.console_packet(member, &packet);
                Ok(())
            }
            ToServer::VoiceRecordable { on } => {
                self.voice_talk(|talk| talk.recordable(member.id.get(), member.connection, on));
                Ok(())
            }
            ToServer::MapObject(report) => {
                let moment = self.moment();
                self.decide(|world| world.map_object_reported(member, report, moment))
            }
            packet => return self.guard_packet(member.id, &packet).map(Ok),
        })
    }

    /// A game's word on its own player: where they sit, what they aim at.
    fn player_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::Sit { sit } => {
                let now = self.moment().now;
                self.decide(|world| world.sat(member, sit, now))
            }
            ToServer::Aim { target } => {
                let requires_spawn = self.requires_spawn();
                self.decide(|world| world.aim_claim(member, target, requires_spawn))
            }
            _ => Ok(()),
        }
    }

    /// A game's shot: judged, and what it did carried out.
    fn shot_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        let ToServer::Shot {
            seen,
            weapon,
            origin,
            direction,
            hit,
            shooter,
            pull,
        } = packet
        else {
            return Ok(());
        };
        let claim = Claim {
            seen,
            weapon,
            origin,
            direction,
            hit,
            shooter,
            pull,
        };
        let (moment, window) = (self.moment(), self.rewind_window());
        let (sight, rules) = (self.sight_settings(), self.shot_rules());
        self.decide(|world| world.shot(member, claim, moment, (window, &sight, rules)))
    }

    /// A game's word on a shared ped it simulates: a task ended, a seat for a ped that rides;
    /// or on what it can do with shared peds.
    fn ped_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::TaskEnded { entity, number } => {
                self.decide(|world| world.task_ended(member, entity, number))
            }
            ToServer::RideSeat {
                entity,
                vehicle,
                seat,
            } => {
                let now = self.moment().now;
                self.decide(|world| world.ride_seat(member, (entity, vehicle, seat), now))
            }
            ToServer::PedSupport(support) => {
                self.decide(|world| world.ped_support(member, support))
            }
            _ => Ok(()),
        }
    }

    /// The parts of a car broken in the game that simulates it.
    fn broken_parts(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::Condition {
                entity,
                doors: doors_off,
                tyres: tyres_burst,
                windows: windows_gone,
                repairs,
            } => {
                let reading = romevi_session::condition::VehicleCondition {
                    doors_off,
                    tyres_burst,
                    windows_gone,
                    repairs,
                };
                self.decide(|world| world.read_condition(member, (entity, reading)))
            }
            _ => Ok(()),
        }
    }

    /// A shared entity's copy is gone from the game that simulates it.
    fn lost_packet(&self, member: &Requester, entity: u32) -> Result<(), Error> {
        let now = self.moment().now;
        let check = self.sync_rules().entities.place;
        self.decide(|world| world.lost_entity(member, entity, now, check))
    }

    /// A game's packet about a vehicle: a proposal or a seat request, put to the resources, then
    /// settled; or what it says of a car (its radio, plate, broken parts or dirt).
    fn vehicle_packet(&self, member: &Requester, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::Propose {
                reference,
                model,
                position,
                rotation,
                velocity,
                engine,
                body,
                flags,
                seat,
            } => {
                self.ask(Pending::Propose {
                    player: member.id,
                    connection: member.connection,
                    reference,
                    model,
                    body: romevi_session::entity::Body {
                        position,
                        rotation,
                        velocity,
                        engine,
                        body,
                        flags,
                        doors: 0,
                        inputs: Default::default(),
                    },
                    seat,
                });
                Ok(())
            }
            ToServer::Seat { entity, seat } => {
                let Some(entity) = EntityId::new(u64::from(entity)) else {
                    return Err(Error::BadFrame);
                };
                self.ask(Pending::Seat {
                    player: member.id,
                    connection: member.connection,
                    entity,
                    seat,
                });
                Ok(())
            }
            ToServer::Radio { entity, station } => {
                self.decide(|world| world.tuned_radio(member, (entity, station)))
            }
            ToServer::Plate { entity, plate } => {
                self.decide(|world| world.read_plate(member, (entity, &plate)))
            }
            broken @ ToServer::Condition { .. } => self.broken_parts(member, broken),
            ToServer::Fuel {
                entity,
                level,
                litres,
            } => {
                let reading = Reading {
                    entity,
                    level,
                    litres,
                };
                self.fuel_read(member, reading);
                Ok(())
            }
            ToServer::FilledUp { entity, level } => {
                self.filled_up(member, (entity, level));
                Ok(())
            }
            ToServer::Dirt { entity, dirt } => {
                let now = self.moment().now;
                self.decide(|world| world.read_dirt(member, (entity, dirt), now))
            }
            ToServer::Alarm { entity, on } => {
                let now = self.moment().now;
                self.decide(|world| world.said_alarm(member, (entity, on), now))
            }
            _ => Ok(()),
        }
    }
}
