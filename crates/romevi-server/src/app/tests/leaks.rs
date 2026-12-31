// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player out of another's view leaves no trace in what that other's game receives: the leak
//! test (`docs/site/owners/visibility.md`, "What is hidden").
//!
//! Two games on a loopback server: the watcher, and the hidden player out of the watcher's view.
//! For a while the hidden player moves and sends body poses; everything the watcher's game
//! receives is decoded: its views, the body poses passed with them and every packet of its push
//! stream. The test fails when any of it names the hidden player or carries a point within
//! [`NEAR_TRACE`] of them, outside what is kept on purpose ([`kept`]).
//!
//! Every order a game can be sent is classified by [`reveals`], one exhaustive `match`: a new
//! order does not compile until someone decides what it reveals.
use std::time::{Duration, Instant};

use romevi_link::{Connection, Listener};
use romevi_script::FightRule;
use romevi_session::body_pose::{BodyPose, Place, REQUIRED_PLACES, Rig, Turn};
use romevi_session::packet::{ToClient, ToServer};
use romevi_session::push::Pushed;
use romevi_session::{Order, PlayerId, Transform, Update};

use crate::{Server, ServerOptions};

/// How long a test waits for what the server sends.
const WAIT: Duration = Duration::from_secs(5);
/// How long a sync waits for the poses and pushes that follow its view.
const SETTLE: Duration = Duration::from_millis(50);
/// How many syncs each game makes while the watcher's game is listened to.
const ROUNDS: usize = 30;
/// A point this near the hidden player (in metres) is a trace of them.
const NEAR_TRACE: f32 = 5.0;
/// Where the hidden player is, from the watcher: out of every view radius (275 m).
const OUT_OF_VIEW: f32 = 400.0;
/// Where a shown player is, from the watcher, for the test that proves traces are found.
const IN_VIEW: f32 = 5.0;
/// How far the hidden player walks each round, in metres.
const STEP: f32 = 0.5;

/// What an order tells a game: nothing of anyone, players' or entities' ids, or places (and
/// the ids beside them).
#[derive(Debug, PartialEq)]
pub(crate) enum Reveal {
    Nothing,
    Ids(Vec<u64>),
    Place { ids: Vec<u64>, at: Vec<[f32; 3]> },
}

/// What `order` reveals. Ids are players' ids and entities' ids alike (an entity's on the wire
/// is its number).
pub(crate) fn reveals(order: &Order) -> Reveal {
    use Reveal::{Ids, Nothing, Place};
    let place = |ids: Vec<u64>, at: Vec<[f32; 3]>| Place { ids, at };
    match order {
        Order::World(_)
        | Order::Features(_)
        | Order::SpawnTaken(_)
        | Order::SpawnHeld(_)
        | Order::GiveWeapon(_)
        | Order::TakeWeapon(_)
        | Order::Armour(_)
        | Order::Relationships(_)
        | Order::FlightRecord(_)
        | Order::Phone(_)
        | Order::PhonePicture(_)
        | Order::AttributeRanks(_)
        | Order::Money(_)
        | Order::Photo(_)
        | Order::Record(_)
        | Order::RecordStop(_)
        | Order::Model(_)
        // The game's own map, as a resource set it.
        | Order::MapPart(_)
        | Order::MapBounds(_)
        | Order::SceneryHide(_)
        | Order::Look(_)
        | Order::BlipDrop(_)
        | Order::MarkerDrop(_)
        | Order::MarksClear(_)
        | Order::Station(_)
        // The viewer's own person and rounds, as the server holds them.
        | Order::Condition(_)
        | Order::Ammo(_)
        // The game's own textures, the same for everyone.
        | Order::TextureReplacements(_)
        // How the effects resources defined sound: numbers, nobody's.
        | Order::VoiceEffects(_)
        | Order::ParticlesStop(_)
        // The items open to the viewer: the game's own item ids.
        | Order::Unlocks(_)
        // The street events' places that are taken, without who hosts them, and the viewer's own
        // event.
        | Order::WorldEvents(_)
        | Order::EventAnswer(_)
        | Order::EventEnd(_) => Nothing,
        // What the server took of the viewer's own event.
        Order::EventEntities(taken) => Ids(taken
            .accepted
            .iter()
            .map(|(_, entity)| u64::from(*entity))
            .collect()),
        // The viewer's own cells of the streets: where the viewer is, not anyone else.
        Order::Streets(_) => Nothing,
        Order::Spawn(spawn) => place(
            Vec::new(),
            vec![[spawn.x as f32, spawn.y as f32, spawn.z as f32]],
        ),
        Order::Teleport(teleport) => place(Vec::new(), vec![teleport.position]),
        Order::LookPreview(preview) => place(Vec::new(), vec![preview.position]),
        Order::InteriorSet(set) => place(Vec::new(), vec![set.at]),
        Order::Damage(damage) => Ids(vec![damage.target, damage.attacker]),
        Order::Refused(refused) => Ids(vec![refused.target]),
        Order::Spared(spared) => Ids(spared.targets.clone()),
        Order::Animation(animation) => Ids(vec![animation.player]),
        Order::BlastRefused(refused) => Ids(vec![refused.id]),
        Order::Proposal(proposal) => Ids(vec![u64::from(proposal.entity)]),
        Order::Tank(tank) => Ids(vec![u64::from(tank.entity)]),
        Order::Seat(seat) => Ids(vec![u64::from(seat.entity)]),
        Order::SeatOrder(order) => Ids(vec![u64::from(order.entity)]),
        Order::Pickup(pickup) => Ids(vec![u64::from(pickup.entity)]),
        Order::StreetAnswer(answer) => Ids(answer
            .accepted
            .iter()
            .chain(&answer.refused)
            .map(|(_, entity)| u64::from(*entity))
            .collect()),
        Order::Appearances(appearances) => Ids(appearances
            .looks
            .iter()
            .map(|(entity, ..)| u64::from(*entity))
            .collect()),
        Order::Looks(looks) => Ids(looks
            .looks
            .iter()
            .map(|(player, ..)| *player)
            .chain(looks.variants.iter().map(|(player, _)| *player))
            .collect()),
        Order::PedLooks(looks) => Ids(looks
            .looks
            .iter()
            .map(|(entity, ..)| u64::from(*entity))
            .collect()),
        Order::PedFights(fights) => Ids(fights
            .styles
            .iter()
            .map(|(entity, _)| *entity)
            .chain(fights.falls.iter().map(|(entity, _)| *entity))
            .map(u64::from)
            .collect()),
        Order::VehicleLooks(looks) => Ids(looks
            .looks
            .iter()
            .map(|(entity, ..)| u64::from(*entity))
            .collect()),
        Order::VehicleParts(told) => Ids(told
            .vehicles
            .iter()
            .map(|one| u64::from(one.entity))
            .collect()),
        Order::WeaponAttachments(attachments) => Ids(attachments
            .players
            .iter()
            .map(|(player, ..)| *player)
            .collect()),
        Order::PassThrough(pass) => Ids(pass.players.clone()),
        Order::PhoneModels(phones) => Ids(phones.players.iter().map(|(player, _)| *player).collect()),
        Order::Carries(carries) => Ids(carries
            .pairs
            .iter()
            .flat_map(|(carrier, carried)| [*carrier, *carried])
            .collect()),
        Order::Fastened(fastened) => Ids(fastened
            .all
            .iter()
            .flat_map(|fastening| [fastening.subject, fastening.target])
            .collect()),
        Order::Sits(sits) => place(
            sits.players.iter().map(|(player, _)| *player).collect(),
            sits.players
                .iter()
                .filter_map(|(_, sit)| sit.map(|sit| sit.at))
                .collect(),
        ),
        // A spectator's camera: where it is, what it looks at, and whom it follows.
        Order::Spectate(spectate) => place(
            vec![spectate.player, u64::from(spectate.entity)],
            std::iter::once(spectate.at).chain(spectate.look).collect(),
        ),
        Order::Explosion(blast) => place(
            vec![blast.owner, blast.projectile, blast.vehicle],
            vec![blast.at],
        ),
        Order::Projectile(projectile) => {
            place(vec![projectile.id, projectile.owner], vec![projectile.at])
        }
        Order::Fire(fire) => place(vec![fire.owner, fire.player, fire.vehicle], vec![fire.at]),
        Order::FireOut(out) => place(Vec::new(), vec![out.at]),
        Order::BlipPut(put) => place(
            put.blips
                .iter()
                .filter_map(|blip| blip.player.or(blip.entity.map(u64::from)))
                .collect(),
            put.blips.iter().map(|blip| blip.position).collect(),
        ),
        Order::BlipMove(moved) => {
            place(Vec::new(), moved.blips.iter().map(|(_, at)| *at).collect())
        }
        // Broken and looted objects of the map near the viewer: where the object stands.
        Order::MapObjects(put) => place(
            Vec::new(),
            put.objects.iter().map(|object| object.position).collect(),
        ),
        Order::ParticlePlay(play) => place(Vec::new(), vec![play.position]),
        // A loop on an entity names it; one at a place, where it runs.
        Order::ParticlesPut(put) => place(
            put.effects
                .iter()
                .filter_map(|effect| effect.entity.map(u64::from))
                .collect(),
            put.effects
                .iter()
                .filter(|effect| effect.entity.is_none())
                .map(|effect| effect.position)
                .collect(),
        ),
        Order::MarkerPut(put) => place(
            Vec::new(),
            put.markers.iter().map(|marker| marker.position).collect(),
        ),
    }
}

/// Orders that may name a hidden player and why (`docs/site/owners/visibility.md`, "What stays
/// visible"): the ids of the players the viewer passes through (its own collisions; ids only),
/// and the phone models resources gave players (an id and a model). The players' looks, weapon
/// attachments, sits, carries and fastenings and the vehicles' looks follow the view.
fn kept(order: &Order) -> bool {
    matches!(order, Order::PassThrough(_) | Order::PhoneModels(_))
}

fn place(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0).unwrap()
}

/// A body pose of a small rig.
fn pose() -> Vec<u8> {
    BodyPose {
        rig: Rig {
            model: 0x705E_61F2,
            bones: 4,
            print: 0xABCD,
        },
        sampled: 1,
        turns: (0..4)
            .map(|bone| Turn {
                bone,
                rotation: [0.0, 0.0, 0.0, 1.0],
            })
            .collect(),
        places: (0..REQUIRED_PLACES)
            .map(|bone| Place {
                bone,
                offset: [0.0, 0.0, 1.0],
            })
            .collect(),
        clips: Vec::new(),
    }
    .encode()
    .unwrap()
}

/// What the watcher's game received.
#[derive(Default)]
struct Received {
    views: Vec<Update>,
    poses: Vec<PlayerId>,
    packets: Vec<ToClient>,
}

/// Two games in the world, the watcher at 0 and the other at `other_at` metres: the server,
/// the watcher, its push stream, and the other.
fn two_games(other_at: f32) -> (Server, Connection, Listener, Connection) {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let mut watcher = Connection::join(address, "watcher", "").unwrap();
    let listener = watcher.listen().unwrap();
    let mut other = Connection::join(address, "other", "").unwrap();
    watcher.report_loaded(0).unwrap();
    other.report_loaded(0).unwrap();
    other
        .synchronize_waiting(0, 1, Some(place(other_at)), &[], WAIT)
        .unwrap();
    (server, watcher, listener, other)
}

/// The other player walks and sends body poses; the watcher syncs. Everything the watcher's
/// game received meanwhile.
fn watch(
    (watcher, listener, other): (&mut Connection, &Listener, &mut Connection),
    other_at: f32,
) -> Received {
    let mut received = Received::default();
    for round in 0..ROUNDS {
        let sequence = round as u32 + 2;
        let x = other_at + STEP * round as f32;
        other
            .synchronize_waiting(0, sequence, Some(place(x)), &[], WAIT)
            .unwrap();
        other.send_body_pose(&pose()).unwrap();
        let view = watcher
            .synchronize_waiting(0, sequence, Some(place(0.0)), &[], WAIT)
            .unwrap();
        received.views.push(view);
        let poses = watcher.body_poses_waiting(SETTLE).unwrap();
        received
            .poses
            .extend(poses.iter().map(|arrived| arrived.sender));
    }
    while let Some(pushed) = listener.wait(SETTLE) {
        if let Pushed::Packets(packets) = pushed {
            received.packets.extend(packets);
        }
    }
    received
}

/// Every trace of player `hidden` (who was within [`NEAR_TRACE`] of the x axis from `from` to
/// `to` metres) in what the watcher received, described.
fn traces(received: &Received, hidden: PlayerId, (from, to): (f32, f32)) -> Vec<String> {
    let near = |at: [f32; 3]| {
        let x = at[0].clamp(from, to);
        let squared = (at[0] - x).powi(2) + at[1].powi(2) + at[2].powi(2);
        squared.sqrt() <= NEAR_TRACE
    };
    let mut found = Vec::new();
    for view in &received.views {
        for (id, pose) in &view.players {
            if *id == hidden || pose.is_some_and(|pose| near(pose.position())) {
                found.push(format!("a view lists {id:?}"));
            }
        }
        for entity in &view.entities {
            if entity.simulator == Some(hidden) || near(entity.body.position) {
                found.push(format!("a view carries entity {:?}", entity.id));
            }
        }
    }
    if received.poses.contains(&hidden) {
        found.push("a body pose was passed on".to_owned());
    }
    for packet in &received.packets {
        let ToClient::Order(order) = packet else {
            found.push(format!("a resource's packet {packet:?}"));
            continue;
        };
        if kept(order) {
            continue;
        }
        let named = match reveals(order) {
            Reveal::Nothing => false,
            Reveal::Ids(ids) => ids.contains(&hidden.get()),
            Reveal::Place { ids, at } => ids.contains(&hidden.get()) || at.into_iter().any(&near),
        };
        if named {
            found.push(format!("an order {order:?}"));
        }
    }
    found
}

#[test]
fn a_player_out_of_view_leaves_no_trace_in_what_a_game_receives() {
    let (_server, mut watcher, listener, mut other) = two_games(OUT_OF_VIEW);
    let received = watch((&mut watcher, &listener, &mut other), OUT_OF_VIEW);
    assert_eq!(received.views.len(), ROUNDS);
    let walked = OUT_OF_VIEW + STEP * ROUNDS as f32;
    let found = traces(&received, other.player_id, (OUT_OF_VIEW, walked));
    assert!(found.is_empty(), "{found:#?}");
}

/// A resource makes `player` invincible, or no longer.
fn protect(server: &Server, player: PlayerId, on: bool) {
    use romevi_session::entity::player_flag::INVINCIBLE;
    server.shared.world(|world| {
        world.set_player_condition(player, INVINCIBLE, on).unwrap();
    });
}

/// Several views of the watcher's, from number `sequence` on, and whom its game was told meanwhile that
/// its player cannot hurt, each time it was. `awaited`: it is told something, however slow the PC is.
fn spared(
    (watcher, listener): (&mut Connection, &Listener),
    sequence: &mut u32,
    awaited: bool,
) -> Vec<Vec<u64>> {
    const VIEWS: usize = 5;
    let until = Instant::now() + WAIT;
    let mut told = Vec::new();
    while told.is_empty() {
        for _ in 0..VIEWS {
            *sequence += 1;
            watcher
                .synchronize_waiting(0, *sequence, Some(place(0.0)), &[], WAIT)
                .unwrap();
        }
        while let Some(pushed) = listener.wait(SETTLE) {
            let Pushed::Packets(packets) = pushed else {
                continue;
            };
            told.extend(packets.into_iter().filter_map(|packet| match packet {
                ToClient::Order(Order::Spared(spared)) => Some(spared.targets),
                _ => None,
            }));
        }
        if !awaited || Instant::now() > until {
            break;
        }
    }
    told
}

#[test]
fn whom_a_player_cannot_hurt_is_told_once_and_only_while_they_are_shown() {
    let (server, mut watcher, listener, other) = two_games(IN_VIEW);
    let (friend, mut sequence) = (other.player_id, 1);
    let mut told = |awaited| spared((&mut watcher, &listener), &mut sequence, awaited);
    let nobody: [Vec<u64>; 1] = [Vec::new()];
    assert_eq!(told(true), nobody, "the first word on a stream");
    assert!(told(false).is_empty(), "nothing new to say");
    protect(&server, friend, true);
    assert_eq!(told(true), [vec![friend.get()]], "once, for many views");
    protect(&server, friend, false);
    assert_eq!(told(true), nobody);
    // Teammates, only while friendly fire is off.
    let rule = |rule| {
        server
            .shared
            .world(|world| world.fight_rules.change("arena", rule));
    };
    for player in [1, 2] {
        rule(FightRule::Team {
            player,
            team: Some("red".to_owned()),
        });
    }
    assert!(told(false).is_empty());
    rule(FightRule::FriendlyFire { enabled: false });
    assert_eq!(told(true), [vec![friend.get()]]);
    // Hidden from this game, they are off its list as they are off its view.
    server
        .shared
        .set_hidden("arena", friend.get(), true)
        .unwrap();
    assert_eq!(told(true), nobody);
}

/// In range, but behind the [`wall`].
const BEHIND: f32 = 40.0;

/// A wall halfway to [`BEHIND`], so wide and tall nothing sees round it.
fn wall() -> crate::config::occluder::OccluderLine {
    crate::config::occluder::OccluderLine {
        name: "wall".to_owned(),
        center: [BEHIND / 2.0, 0.0, 0.0],
        size: [0.5, 200.0, 100.0],
        heading: 0.0,
    }
}

#[test]
fn a_player_in_range_behind_a_box_leaves_no_trace_in_what_a_game_receives() {
    let (server, mut watcher, listener, mut other) = two_games(BEHIND);
    server.shared.name_occluder(&wall()).unwrap();
    // Nor that the watcher could not hurt them.
    protect(&server, other.player_id, true);
    let received = watch((&mut watcher, &listener, &mut other), BEHIND);
    assert_eq!(received.views.len(), ROUNDS);
    let walked = BEHIND + STEP * ROUNDS as f32;
    let found = traces(&received, other.player_id, (BEHIND, walked));
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_hidden_player_and_vehicle_leave_no_trace_until_they_are_shown_again() {
    use romevi_session::entity::Body;
    let (server, mut watcher, listener, mut other) = two_games(BEHIND);
    let car = server
        .shared
        .create_vehicle("test", 0x0123_4567, &Body::at([BEHIND, 0.0, 0.0], 0.0))
        .unwrap();
    let unseen = other.player_id;
    let hide = |hidden: bool| {
        for id in [unseen.get(), u64::from(car.get())] {
            server.shared.set_hidden("test", id, hidden).unwrap();
        }
    };
    hide(true);
    protect(&server, unseen, true);
    let received = watch((&mut watcher, &listener, &mut other), BEHIND);
    assert_eq!(received.views.len(), ROUNDS);
    let walked = BEHIND + STEP * ROUNDS as f32;
    let found = traces(&received, unseen, (BEHIND, walked));
    assert!(found.is_empty(), "{found:#?}");
    // Who sees all is sent both, and so is everyone once they are shown again.
    let mut sequence = ROUNDS as u32 + 2;
    let mut shown = |watcher: &mut Connection| {
        sequence += 1;
        let view = watcher
            .synchronize_waiting(0, sequence, Some(place(0.0)), &[], WAIT)
            .unwrap();
        (
            view.players.iter().any(|(id, _)| *id == unseen),
            view.entities.iter().any(|entity| entity.id == car),
        )
    };
    assert_eq!(shown(&mut watcher), (false, false));
    let watching = watcher.player_id.get();
    let all = |on| server.shared.set_sees_all("test", watching, on);
    assert!(all(true));
    assert_eq!(shown(&mut watcher), (true, true));
    assert!(all(false));
    assert_eq!(shown(&mut watcher), (false, false));
    hide(false);
    assert_eq!(shown(&mut watcher), (true, true));
}

#[test]
fn the_traces_of_a_player_in_view_are_found() {
    // The same test with the other player in view: it must find them, or it proves nothing.
    let (_server, mut watcher, listener, mut other) = two_games(IN_VIEW);
    let received = watch((&mut watcher, &listener, &mut other), IN_VIEW);
    let walked = IN_VIEW + STEP * ROUNDS as f32;
    let found = traces(&received, other.player_id, (IN_VIEW, walked));
    assert!(found.iter().any(|trace| trace.starts_with("a view lists")));
    assert!(found.iter().any(|trace| trace.contains("body pose")));
}

#[test]
fn the_roster_and_a_look_at_it_carry_names_and_ids_only() {
    // The roster every game reads, and `inspect`'s (which needs the server's key, the same a
    // game joins with): no player's place in either.
    let (server, mut watcher, _listener, _other) = two_games(OUT_OF_VIEW);
    let roster = watcher.snapshot().unwrap();
    assert_eq!(roster.players.len(), 2);
    assert!(roster.players.iter().all(|player| player.motion.is_none()));
    let address = server.local_addr().unwrap();
    let inspected = romevi_link::inspect(address, romevi_quic::Trust::Loopback, "").unwrap();
    assert_eq!(inspected.players.len(), 2);
    assert!(
        inspected
            .players
            .iter()
            .all(|player| player.motion.is_none())
    );
}

#[test]
fn an_order_naming_a_player_reveals_them() {
    let damage = Order::Damage(romevi_session::order::Damage {
        target: 7,
        attacker: 0,
        weapon: 0,
        damage: 1.0,
        health: 99.0,
        dead: false,
        armour: None,
        bone: 0,
        cause: None,
    });
    assert_eq!(reveals(&damage), Reveal::Ids(vec![7, 0]));
    let teleport = Order::Teleport(romevi_session::order::Teleport {
        position: [1.0, 2.0, 3.0],
        heading: None,
    });
    assert_eq!(
        reveals(&teleport),
        Reveal::Place {
            ids: Vec::new(),
            at: vec![[1.0, 2.0, 3.0]]
        }
    );
    assert_eq!(
        reveals(&Order::FlightRecord(romevi_session::order::FlightRecord {})),
        Reveal::Nothing
    );
}

/// A model for the vehicles of the look test: any number, the server does not know models.
const MODEL: u64 = 0x0123_4567;

/// The vehicles whose looks `received` carries.
fn looked(received: &Received) -> Vec<u32> {
    received
        .packets
        .iter()
        .filter_map(|packet| match packet {
            ToClient::Order(Order::VehicleLooks(told)) => {
                Some(told.looks.iter().map(|(id, ..)| *id))
            }
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn a_vehicle_s_look_goes_only_to_the_games_that_show_it() {
    use romevi_session::VehicleLook;
    use romevi_session::entity::Body;
    let (server, mut watcher, listener, mut other) = two_games(IN_VIEW);
    let hub = &server.shared;
    let near = hub
        .create_vehicle("test", MODEL, &Body::at([IN_VIEW * 2.0, 0.0, 0.0], 0.0))
        .unwrap();
    let far = hub
        .create_vehicle("test", MODEL, &Body::at([OUT_OF_VIEW, 0.0, 0.0], 0.0))
        .unwrap();
    for id in [near, far] {
        hub.set_vehicle_look(id, Some(VehicleLook::new(7, vec![1])))
            .unwrap();
    }
    let received = watch((&mut watcher, &listener, &mut other), IN_VIEW);
    let looked = looked(&received);
    assert!(looked.contains(&near.get()), "{looked:?}");
    assert!(!looked.contains(&far.get()), "{looked:?}");
}

/// A game that said it can is told everything on the vehicles it shows, each as it comes into its
/// view, and no older order for them.
#[test]
fn everything_on_a_vehicle_goes_only_to_the_games_that_show_it() {
    use romevi_session::VehicleLook;
    use romevi_session::entity::Body;
    let (server, mut watcher, listener, mut other) = two_games(IN_VIEW);
    let hub = &server.shared;
    watcher.push(&ToServer::FittedSupport).unwrap();
    let near = hub
        .create_vehicle("test", MODEL, &Body::at([IN_VIEW * 2.0, 0.0, 0.0], 0.0))
        .unwrap();
    let far = hub
        .create_vehicle("test", MODEL, &Body::at([OUT_OF_VIEW, 0.0, 0.0], 0.0))
        .unwrap();
    for id in [near, far] {
        hub.restore_vehicle_parts(id, (0, vec![1, 2])).unwrap();
        hub.set_vehicle_look(id, Some(VehicleLook::new(0, vec![3])))
            .unwrap();
    }
    let received = watch((&mut watcher, &listener, &mut other), IN_VIEW);
    let told = received.packets.iter().filter_map(|packet| match packet {
        ToClient::Order(Order::VehicleParts(told)) => Some(&told.vehicles),
        _ => None,
    });
    let last = told.flatten().last().expect("the order vehicleParts");
    assert_eq!(last.entity, near.get());
    assert_eq!((&last.fitted.0[..], &last.on[..]), (&[1, 2][..], &[3][..]));
    assert!(looked(&received).is_empty());
}
