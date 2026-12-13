//! The fight referee's side of the server (`fights` holds the rules): a game's shot is judged
//! here, the damage and deaths are ordered to the games concerned over their push streams, and
//! resources are told (`romevi:playerDamaged`, `romevi:playerDied`). The events resources hear
//! carry the bone hit and the body part the server names from it ([`part`]): the game sends the
//! bone's tag alone, and a part is never taken from it.
//!
//! Orders to games, as events on the push stream:
//!
//! - `romevi:damage` `{target, attacker, weapon, damage, health, dead, bone}`: the target's
//!   health is now `health` (the game's units); `dead` when it died; `bone` the game's tag of the
//!   bone hit (0: none or unknown). Sent to the target's game,
//!   the attacker's, and every game that has the target in view. A resource's
//!   `SetPlayerHealth` is ordered the same way, with no attacker and no damage.
//! - `romevi:refused` `{target, code}`: to the shooter, a hit the server did not take, and why
//!   (`fights::Refusal`).
//!
//! A target may be a shared ped (its entity id) and a shot a shared ped's, which its simulating
//! game claims (phase 4, `crate::npcs`): the same rule, with the ped's own history and health.
//! Shooter and target are in the claiming game's routing bucket (`crate::buckets`), or the shot
//! is refused as theirs would be.
//!
//! Resources' orders to a player's own character, given the player's id where a ped's is taken
//! (`resources/peds.rs`), go the same way:
//!
//! - `romevi:giveWeapon` `[weapon]`: the game gives its player the weapon (a `WEAPONSPEC_` key)
//!   and puts it in hand.
//! - `romevi:armour` `[amount]`: the game sets its player's armour.

use std::time::Instant;

use romevi_session::bones;
use romevi_session::entity::EntityId;
use romevi_session::packet::Hit;
use romevi_session::resource::Event;
use romevi_session::{Error, PlayerId};
use serde_json::json;

use crate::fights::{self, Death, Fighter, Refusal, Shot};
use crate::resources::Outgoing;
use crate::{Requester, Shared};

pub(crate) const DAMAGE: &str = "romevi:damage";
const REFUSED: &str = "romevi:refused";
pub(crate) const PLAYER_DAMAGED: &str = "romevi:playerDamaged";
const PLAYER_DIED: &str = "romevi:playerDied";

/// The body part bone `tag` belongs to, as resources hear it: its name, or null for 0 and any tag
/// that is not one of the ped skeleton's ([`bones::BONES`]).
pub(crate) fn part(tag: u32) -> serde_json::Value {
    bones::part_name(tag).map_or(serde_json::Value::Null, serde_json::Value::from)
}

/// What the server keeps of a player for the ped functions ([`Shared::player_state`]).
pub(crate) struct PlayerState {
    /// In the game's units.
    pub(crate) max_health: f32,
    /// The weapon in hand as their game last reported it; 0 for none or unknown.
    pub(crate) weapon: u32,
}

/// What one fight decision sends: orders to games, events to resources.
#[derive(Default)]
pub(crate) struct Decisions {
    pub(crate) orders: Vec<(PlayerId, Event)>,
    pub(crate) resources: Vec<(u64, Event)>,
}

impl Decisions {
    pub(crate) fn order(&mut self, to: impl IntoIterator<Item = PlayerId>, event: &Event) {
        for id in to {
            if !self
                .orders
                .iter()
                .any(|(other, e)| *other == id && e == event)
            {
                self.orders.push((id, event.clone()));
            }
        }
    }
}

impl Shared {
    /// The hit-rewind window: `hit_rewind_ms` (0 to 1000), 200 when not set.
    pub(crate) fn rewind_window(&self) -> u32 {
        self.convars
            .read()
            .ok()
            .and_then(|convars| convars.get("hit_rewind_ms")?.trim().parse::<u32>().ok())
            .map_or(fights::DEFAULT_REWIND_MS, |ms| {
                ms.min(fights::MAX_REWIND_MS)
            })
    }

    /// A shot from `member`'s game (`fight.shot`): its player's, or (`shooter`) a shared ped's
    /// that game simulates. Judged, and what it decided sent. The target is a player, or a
    /// shared ped by its entity id (`crate::npcs`).
    pub(crate) fn shot(
        &self,
        member: &Requester,
        seen: u32,
        weapon: u32,
        ray: ([f32; 3], [f32; 3]),
        hit: Option<Hit>,
        shooter: Option<u32>,
    ) -> Result<(), Error> {
        let decisions = self.judge_shot(member, seen, weapon, ray, hit, shooter)?;
        self.send(decisions);
        Ok(())
    }

    /// What [`Shared::shot`] decides, not yet sent.
    fn judge_shot(
        &self,
        member: &Requester,
        seen: u32,
        weapon: u32,
        (origin, direction): ([f32; 3], [f32; 3]),
        hit: Option<Hit>,
        shooter: Option<u32>,
    ) -> Result<Decisions, Error> {
        let window = self.rewind_window();
        let (now, clock) = (Instant::now(), self.clock());
        let requires_spawn = self.requires_spawn();
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let epoch = lobby.world_epoch;
            let in_world = |lobby: &crate::Lobby, id: PlayerId| {
                lobby.seats.get(&id).is_some_and(|seat| {
                    seat.left.is_none()
                        && seat.loaded == Some(epoch)
                        && (!requires_spawn || seat.spawned)
                })
            };
            let shooter = match shooter {
                None => None,
                Some(id) => Some(EntityId::new(u64::from(id)).ok_or(Error::BadFrame)?),
            };
            let crate::Lobby {
                seats, entities, ..
            } = &mut *lobby;
            let seat = seats
                .get_mut(&member.id)
                .filter(|seat| seat.connection == member.connection && seat.left.is_none())
                .ok_or(Error::Key)?;
            // A game shoots no faster than any weapon can: its player, and each of its peds.
            let rated = match shooter {
                None => seat.standing.shoot(now),
                Some(ped) => entities
                    .get_mut(ped)
                    .is_none_or(|entity| crate::npcs::shoot(&mut entity.life, now)),
            };
            if !rated {
                return Err(Error::Rate);
            }
            let Some(hit) = hit else {
                return Ok(decisions);
            };
            let shot = Shot {
                seen,
                weapon,
                origin,
                direction,
                hit,
            };
            let attacker = shooter.map_or(member.id.get(), |ped| u64::from(ped.get()));
            let verdict = {
                let rules = self.rules.lock().unwrap_or_else(|e| e.into_inner());
                let lobby = &*lobby;
                // A fight is within one routing bucket: the claiming game's.
                let bucket = lobby.entities.routing.bucket_of(member.id);
                let fighter = |id: u64| -> Option<Fighter<'_>> {
                    if lobby.entities.bucket_of(PlayerId::new(id)) != bucket {
                        return None;
                    }
                    match EntityId::new(id) {
                        Some(ped) => crate::npcs::fighter(&lobby.entities, ped),
                        None => {
                            let player = PlayerId::new(id);
                            let pose = lobby.pose(player).filter(|_| in_world(lobby, player));
                            lobby.seats.get(&player).map(|seat| {
                                Fighter::player(
                                    player,
                                    &seat.standing,
                                    pose.map(|pose| pose.position()),
                                )
                            })
                        }
                    }
                };
                // A ped's shot is its simulating game's to claim.
                let simulates = shooter.is_none_or(|ped| {
                    lobby.entities.get(ped).is_some_and(|entity| {
                        entity.kind == romevi_session::entity::Kind::Ped
                            && entity.simulator == Some(member.id)
                    })
                });
                match (fighter(attacker).filter(|_| simulates), fighter(hit.target)) {
                    (None, _) => Err(Refusal::Shooter),
                    (_, None) => Err(Refusal::Target),
                    (Some(_), Some(_)) if crate::npcs::invincible(&lobby.entities, hit.target) => {
                        Err(Refusal::Invincible)
                    }
                    (Some(by), Some(on)) => fights::judge(&shot, clock, window, &by, &on, &rules),
                }
            };
            match verdict {
                Err(refusal) => {
                    if let Ok(event) = Event::new(
                        REFUSED,
                        vec![json!({"target": hit.target, "code": refusal as u32})],
                    ) {
                        decisions.order([member.id], &event);
                    }
                }
                Ok(points) => match EntityId::new(hit.target) {
                    Some(ped) => crate::npcs::hurt(
                        &mut lobby,
                        ped,
                        crate::npcs::Blow {
                            attacker,
                            claimant: member.id,
                            weapon,
                            points,
                            bone: hit.bone,
                        },
                        now,
                        &mut decisions,
                    ),
                    None => {
                        let target = PlayerId::new(hit.target);
                        let seat = lobby.seats.get_mut(&target).ok_or(Error::Key)?;
                        let (_, max) = seat.standing.health();
                        let amount = points / 100.0 * max;
                        let (health, killed) =
                            seat.standing
                                .harm(amount, Some(PlayerId::new(attacker)), weapon, now);
                        let watchers = watchers(&lobby, target, member.id);
                        if let Ok(event) = Event::new(
                            DAMAGE,
                            vec![json!({
                                "target": target.get(),
                                "attacker": attacker,
                                "weapon": weapon,
                                "damage": amount,
                                "health": health,
                                "dead": killed,
                                "bone": hit.bone,
                            })],
                        ) {
                            decisions.order(watchers, &event);
                        }
                        if let Ok(event) = Event::new(
                            PLAYER_DAMAGED,
                            vec![json!({
                                "attacker": attacker,
                                "weapon": weapon,
                                "damage": amount,
                                "health": health,
                                "bone": hit.bone,
                                "part": part(hit.bone),
                            })],
                        ) {
                            decisions.resources.push((target.get(), event));
                        }
                        if killed {
                            died(
                                &mut decisions,
                                target,
                                Death {
                                    killer: Some(PlayerId::new(attacker)),
                                    weapon,
                                    bone: hit.bone,
                                },
                                None,
                            );
                        }
                    }
                },
            }
        }
        Ok(decisions)
    }

    /// A resource's `SetPlayerHealth`: player `id`'s health is `health` (the game's units, at
    /// most their maximum), ordered to the games that see them as damage is; at 0 they die,
    /// nobody's kill, and resources hear of it. Refused for a player not here or dead.
    /// What the server keeps of player `id` that the ped functions read for a player's id; none
    /// for no such player.
    pub(crate) fn player_state(&self, id: PlayerId) -> Option<PlayerState> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let seat = lobby.seats.get(&id).filter(|seat| seat.left.is_none())?;
        let weapon = lobby
            .players
            .get(&id)
            .and_then(|player| player.motion)
            .and_then(|motion| motion.transform)
            .and_then(|pose| pose.combat())
            .map_or(0, |combat| combat.weapon);
        Some(PlayerState {
            max_health: seat.standing.health().1,
            weapon,
        })
    }

    /// Order player `id`'s game to do `event` to its own character, on its push stream.
    pub(crate) fn order_player(&self, id: PlayerId, event: &Event) -> Result<(), &'static str> {
        if self.player_state(id).is_none() {
            return Err("no such player");
        }
        let token = event.token().map_err(|_| "the order is too large")?;
        let streams = self.streams.lock().map_err(|_| "the server is closing")?;
        let (_, stream) = streams
            .get(&id)
            .ok_or("the player's game is not connected yet")?;
        stream
            .send(Outgoing::Events(vec![token]))
            .map_err(|_| "the player's game is not connected")
    }

    pub(crate) fn set_player_health(&self, id: PlayerId, health: f32) -> Result<(), &'static str> {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let seat = lobby
                .seats
                .get_mut(&id)
                .filter(|seat| seat.left.is_none())
                .ok_or("no such player")?;
            let (health, killed) = seat
                .standing
                .set(health, Instant::now())
                .ok_or("dead (SpawnPlayer brings them back), or not a number")?;
            let watchers = watchers(&lobby, id, id);
            if let Ok(event) = Event::new(
                DAMAGE,
                vec![json!({
                    "target": id.get(),
                    "attacker": 0,
                    "weapon": 0,
                    "damage": 0.0,
                    "health": health,
                    "dead": killed,
                    "bone": 0,
                })],
            ) {
                decisions.order(watchers, &event);
            }
            if killed {
                died(
                    &mut decisions,
                    id,
                    Death {
                        killer: None,
                        weapon: 0,
                        bone: 0,
                    },
                    None,
                );
            }
        }
        self.send(decisions);
        Ok(())
    }

    /// A death the player's own game reported (its world killed them): ordered to the games
    /// that see them, and told to resources.
    pub(crate) fn reported_death(&self, player: PlayerId, death: Death) {
        let mut decisions = Decisions::default();
        {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let watchers = watchers(&lobby, player, player);
            died(&mut decisions, player, death, Some(watchers));
        }
        self.send(decisions);
    }

    /// Send what was decided: each order on its player's push stream, the events to the
    /// resources.
    pub(crate) fn send(&self, decisions: Decisions) {
        if let Ok(streams) = self.streams.lock() {
            for (id, event) in decisions.orders {
                if let (Some((_, stream)), Ok(token)) = (streams.get(&id), event.token()) {
                    let _ = stream.send(Outgoing::Events(vec![token]));
                }
            }
        }
        if let Some(service) = self.resources.get()
            && !service.events(decisions.resources)
        {
            warn!(
                "server",
                "the resources' queue is full; a server event was dropped"
            );
        }
    }
}

/// Who is told about `target`: its own game, `other`'s, and every game that has it in view.
pub(crate) fn watchers(lobby: &crate::Lobby, target: PlayerId, other: PlayerId) -> Vec<PlayerId> {
    let mut watchers = vec![target, other];
    watchers.extend(
        lobby
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.viewer
                    .lock()
                    .is_ok_and(|viewer| viewer.shown().contains(&target))
            })
            .map(|(id, _)| *id),
    );
    watchers.sort();
    watchers.dedup();
    watchers
}

/// The decisions a death makes: the order to the games (when `watchers` are given: a death
/// the referee declared was ordered with its damage) and the resources' event.
pub(crate) fn died(
    decisions: &mut Decisions,
    player: PlayerId,
    death: Death,
    watchers: Option<Vec<PlayerId>>,
) {
    if let Some(watchers) = watchers
        && let Ok(event) = Event::new(
            DAMAGE,
            vec![json!({
                "target": player.get(),
                "attacker": death.killer.map_or(0, PlayerId::get),
                "weapon": death.weapon,
                "damage": 0.0,
                "health": 0.0,
                "dead": true,
                "bone": death.bone,
            })],
        )
    {
        decisions.order(watchers, &event);
    }
    if let Ok(event) = Event::new(
        PLAYER_DIED,
        vec![json!({
            "killer": death.killer.map(PlayerId::get),
            "weapon": death.weapon,
            "bone": death.bone,
            "part": part(death.bone),
        })],
    ) {
        decisions.resources.push((player.get(), event));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use romevi_session::packet::{Hit, ToServer};
    use romevi_session::{Action, Combat, Connection, Pushed, Transform};

    use crate::{Server, ServerOptions};

    const PISTOL: u32 = 0x6370_1876;

    fn pose(x: f32) -> Transform {
        Transform::new([x, 0.0, 0.0], 0.0)
            .unwrap()
            .with_action(Action::default())
            .unwrap()
            .with_combat(Some(Combat {
                weapon: PISTOL,
                health: 200,
                max_health: 200,
                aim: None,
            }))
            .unwrap()
    }

    /// The next `romevi:damage` or `romevi:refused` order on a push stream.
    fn order(stream: &romevi_session::Listener) -> (String, serde_json::Value) {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < until {
            if let Some(Pushed::Events(events)) = stream.wait(Duration::from_millis(100))
                && let Some(event) = events
                    .into_iter()
                    .find(|event| event.name == super::DAMAGE || event.name == super::REFUSED)
            {
                return (event.name, event.args[0].clone());
            }
        }
        panic!("no order came");
    }

    #[test]
    fn a_resource_sets_a_player_s_health_and_the_games_are_ordered_it() {
        let server = Server::bind(ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let listener = server.listener.try_clone().unwrap();
        let shared = Arc::clone(&server.shared);
        thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    let _ = shared.serve(socket);
                });
            }
        });
        let mut game = Connection::join(server.local_addr().unwrap(), "player", "").unwrap();
        game.report_loaded(0).unwrap();
        game.synchronize(0, 1, Some(pose(0.0))).unwrap();
        let stream = game.listen().unwrap();
        let id = game.player_id;
        assert!(
            server
                .shared
                .set_player_health(romevi_session::PlayerId::new(999), 50.0)
                .is_err()
        );
        // Down to 60, then up to all of it (200, the most) at once: a resource's word is not
        // held to the regeneration limit, and the game's reports sent before it had the order
        // do not undo it.
        for (set, health) in [(60.0, 60.0), (5000.0, 200.0)] {
            server.shared.set_player_health(id, set).unwrap();
            let (name, order) = order(&stream);
            assert_eq!(name, super::DAMAGE);
            assert_eq!(
                (order["health"].as_f64(), order["dead"].as_bool()),
                (Some(health), Some(false))
            );
            assert_eq!(order["attacker"], 0);
            game.synchronize(
                0,
                2,
                Some(
                    pose(0.0)
                        .with_combat(Some(Combat {
                            weapon: PISTOL,
                            health: 100,
                            max_health: 200,
                            aim: None,
                        }))
                        .unwrap(),
                ),
            )
            .unwrap();
            let lobby = server.shared.lobby.lock().unwrap();
            assert_eq!(f64::from(lobby.seats[&id].standing.health().0), health);
        }
        // At 0 they die, and the dead are not set.
        server.shared.set_player_health(id, 0.0).unwrap();
        let (_, order) = order(&stream);
        assert_eq!(order["dead"], true);
        assert!(server.shared.set_player_health(id, 100.0).is_err());
    }

    #[test]
    fn a_hit_the_server_takes_is_ordered_to_both_games_until_the_victim_dies() {
        let server = Server::bind(ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let listener = server.listener.try_clone().unwrap();
        let shared = Arc::clone(&server.shared);
        thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    let _ = shared.serve(socket);
                });
            }
        });
        let address = server.local_addr().unwrap();
        let mut shooter = Connection::join(address, "shooter", "").unwrap();
        let mut victim = Connection::join(address, "victim", "").unwrap();
        let mut sequence = 0;
        for (client, x) in [(&mut shooter, 0.0), (&mut victim, 10.0)] {
            client.report_loaded(0).unwrap();
            sequence += 1;
            client.synchronize(0, sequence, Some(pose(x))).unwrap();
        }
        // The shooter's view lists the victim: it is in view, and told of it.
        sequence += 1;
        shooter.synchronize(0, sequence, Some(pose(0.0))).unwrap();
        let (shooter_stream, victim_stream) = (shooter.listen().unwrap(), victim.listen().unwrap());
        let shoot = |shooter: &mut Connection, target: u64, x: f32| {
            shooter
                .push(&ToServer::Shot {
                    seen: server.shared.clock(),
                    weapon: PISTOL,
                    origin: [0.0, 0.0, 1.0],
                    direction: [1.0, 0.0, 0.0],
                    hit: Some(Hit {
                        target,
                        point: [x, 0.0, 1.0],
                        bone: 0,
                    }),
                    shooter: None,
                })
                .unwrap();
        };
        let target = victim.player_id.get();
        // A hit 10 m beside where the victim is: refused, and only the shooter is told.
        shoot(&mut shooter, target, 20.0);
        let (name, refused) = order(&shooter_stream);
        assert_eq!(name, super::REFUSED);
        assert_eq!(refused["code"], 4);
        // A pistol takes 25 points of 100: 50 of the victim's 200.
        shoot(&mut shooter, target, 10.0);
        for stream in [&victim_stream, &shooter_stream] {
            let (name, damage) = order(stream);
            assert_eq!(name, super::DAMAGE);
            assert_eq!(damage["health"], 150.0);
            assert_eq!(damage["dead"], false);
            assert_eq!(damage["attacker"], shooter.player_id.get());
        }
        for left in [100.0, 50.0, 0.0] {
            shoot(&mut shooter, target, 10.0);
            let (_, damage) = order(&victim_stream);
            assert_eq!(damage["health"], left);
            assert_eq!(damage["dead"], left == 0.0);
        }
        // Dead: hits on it are refused. (The shooter's stream carried the damage orders
        // before it.)
        shoot(&mut shooter, target, 10.0);
        loop {
            let (name, refused) = order(&shooter_stream);
            if name == super::REFUSED {
                assert_eq!(refused["code"], 3);
                break;
            }
        }
    }

    /// `SKEL_Head`'s tag in this game.
    const SKEL_HEAD: u32 = 0x34C5_3E77;

    #[test]
    fn the_server_names_the_part_from_the_tag_alone() {
        assert_eq!(super::part(SKEL_HEAD), "head");
        assert_eq!(
            super::part(romevi_session::natives::joaat("SKEL_L_Calf")),
            "leftLeg"
        );
        // None, the root, and a tag that is no bone of this game's ped skeleton: no part.
        for unknown in [0, 0x6686_685C, 31086, u32::MAX] {
            assert_eq!(super::part(unknown), serde_json::Value::Null, "{unknown}");
        }
    }

    #[test]
    fn a_death_carries_the_killing_blow_s_bone_and_part() {
        let mut decisions = super::Decisions::default();
        let player = romevi_session::PlayerId::new(3);
        super::died(
            &mut decisions,
            player,
            crate::fights::Death {
                killer: Some(romevi_session::PlayerId::new(4)),
                weapon: PISTOL,
                bone: SKEL_HEAD,
            },
            Some(vec![player]),
        );
        let (to, died) = &decisions.resources[0];
        assert_eq!((*to, died.name.as_str()), (3, super::PLAYER_DIED));
        assert_eq!(died.args[0]["killer"], 4);
        assert_eq!(died.args[0]["bone"], SKEL_HEAD);
        assert_eq!(died.args[0]["part"], "head");
        assert_eq!(decisions.orders[0].1.args[0]["bone"], SKEL_HEAD);
        // Nobody's death (a resource set the health to 0): no bone, no part.
        let mut decisions = super::Decisions::default();
        super::died(
            &mut decisions,
            player,
            crate::fights::Death {
                killer: None,
                weapon: 0,
                bone: 0,
            },
            None,
        );
        assert_eq!(decisions.resources[0].1.args[0]["bone"], 0);
        assert_eq!(
            decisions.resources[0].1.args[0]["part"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn hits_tell_resources_the_bone_and_the_part_and_the_last_one_the_death() {
        let server = Server::bind(ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let listener = server.listener.try_clone().unwrap();
        let shared = Arc::clone(&server.shared);
        thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    let _ = shared.serve(socket);
                });
            }
        });
        let address = server.local_addr().unwrap();
        let mut shooter = Connection::join(address, "shooter", "").unwrap();
        let mut victim = Connection::join(address, "victim", "").unwrap();
        for (sequence, (client, x)) in [(&mut shooter, 0.0), (&mut victim, 10.0)]
            .into_iter()
            .enumerate()
        {
            client.report_loaded(0).unwrap();
            client
                .synchronize(0, sequence as u32 + 1, Some(pose(x)))
                .unwrap();
        }
        let member = {
            let lobby = server.shared.lobby.lock().unwrap();
            crate::Requester {
                id: shooter.player_id,
                connection: lobby.seats[&shooter.player_id].connection,
            }
        };
        let target = victim.player_id.get();
        let shoot = |bone: u32| {
            server
                .shared
                .judge_shot(
                    &member,
                    server.shared.clock(),
                    PISTOL,
                    ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
                    Some(Hit {
                        target,
                        point: [10.0, 0.0, 1.0],
                        bone,
                    }),
                    None,
                )
                .unwrap()
        };
        // A bone the game does not have: the tag as sent, no part.
        let decisions = shoot(31086);
        let (_, damaged) = &decisions.resources[0];
        assert_eq!(damaged.name, super::PLAYER_DAMAGED);
        assert_eq!(damaged.args[0]["bone"], 31086);
        assert_eq!(damaged.args[0]["part"], serde_json::Value::Null);
        // The head: named by the server.
        for _ in 0..2 {
            let decisions = shoot(SKEL_HEAD);
            assert_eq!(decisions.resources.len(), 1);
            assert_eq!(decisions.resources[0].1.args[0]["part"], "head");
        }
        // The killing blow, to the left calf: the death carries it.
        let calf = romevi_session::natives::joaat("SKEL_L_Calf");
        let decisions = shoot(calf);
        let named: Vec<&str> = decisions
            .resources
            .iter()
            .map(|(_, event)| event.name.as_str())
            .collect();
        assert_eq!(named, [super::PLAYER_DAMAGED, super::PLAYER_DIED]);
        let died = &decisions.resources[1].1.args[0];
        assert_eq!(died["killer"], shooter.player_id.get());
        assert_eq!(died["bone"], calf);
        assert_eq!(died["part"], "leftLeg");
    }
}
