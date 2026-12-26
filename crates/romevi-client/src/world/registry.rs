// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server id to game handle, for every kind: what this game has for the shared vehicles, peds
//! and objects, and for the other players' stand-ins; and the streets' word on an empty routing
//! bucket. Each feature writes its own entries; every
//! other module reads them here instead of reaching into the feature.
//!
//! A feature writes when its handles may have changed: at the end of its frame step, and when it
//! adopts an entity of this game's own for the shared streets. Nothing else changes them, so a
//! reader sees what the feature has.
//!
//! The API objects among an in-game function's arguments become this game's handles here too
//! ([`shared_local`], [`player_ped`], [`arrive`]).

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use serde_json::Value;

use crate::game::native;
use crate::game::natives::{hand_out, run};
use crate::world::registry;

/// One copy in this game: a shared entity's, or a player's stand-in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Entry {
    /// This game's entity, once it is made.
    pub(crate) live: Option<u128>,
    /// This game simulates it.
    pub(crate) simulating: bool,
    /// Where it is while it is being made: the streets sweep nothing near.
    pub(crate) making: Option<[f32; 3]>,
}

/// What the features wrote.
struct Registry {
    vehicles: BTreeMap<EntityId, Entry>,
    peds: BTreeMap<EntityId, Entry>,
    objects: BTreeMap<EntityId, u128>,
    stand_ins: BTreeMap<PlayerId, Entry>,
    /// Where each player's stand-in sits, when it sits in a copy of a shared vehicle.
    riders: BTreeMap<PlayerId, (u128, i8)>,
    /// The players whose stand-ins are on the game's own way into a copy's seat or out of it.
    ways: Vec<PlayerId>,
    /// The cars of the player's own this game keeps: never proposed, never removed.
    kept: Vec<u128>,
    /// The streets say the player's routing bucket has no population: the game spawns none.
    streets_empty: bool,
    /// The other players whose stand-ins, and the entities whose copies, resources fastened here: the attachment
    /// moves them, not their samples.
    fastened: Vec<u64>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry::new());

impl Registry {
    const fn new() -> Self {
        Self {
            vehicles: BTreeMap::new(),
            peds: BTreeMap::new(),
            objects: BTreeMap::new(),
            stand_ins: BTreeMap::new(),
            riders: BTreeMap::new(),
            ways: Vec::new(),
            kept: Vec::new(),
            streets_empty: false,
            fastened: Vec::new(),
        }
    }
}

/// The live entity of `key`'s copy.
fn live<K: Ord>(entries: &BTreeMap<K, Entry>, key: &K) -> Option<u128> {
    entries.get(key)?.live
}

/// Every copy that is made: its key, this game's entity, and whether this game simulates it.
fn made<K: Ord + Clone>(entries: &BTreeMap<K, Entry>) -> Vec<(K, u128, bool)> {
    entries
        .iter()
        .filter_map(|(key, entry)| Some((key.clone(), entry.live?, entry.simulating)))
        .collect()
}

/// The places of the copies being made. Test-only: the reference [`Copies::making`] is checked
/// against.
#[cfg(test)]
fn making<K>(entries: &BTreeMap<K, Entry>) -> Vec<[f32; 3]> {
    entries.values().filter_map(|entry| entry.making).collect()
}

/// Every copy that is made, as [`made`] lists them, read in place.
fn made_in_place<K: Ord + Clone>(
    entries: &BTreeMap<K, Entry>,
) -> impl Iterator<Item = (K, u128, bool)> + '_ {
    entries
        .iter()
        .filter_map(|(key, entry)| Some((key.clone(), entry.live?, entry.simulating)))
}

/// The places of the copies being made, read in place.
fn making_in_place<K>(entries: &BTreeMap<K, Entry>) -> impl Iterator<Item = [f32; 3]> + '_ {
    entries.values().filter_map(|entry| entry.making)
}

/// The copies as the features wrote them, read in place under the registry's one lock
/// ([`read_in_place`]): no list is built for them.
pub(crate) struct Copies<'a> {
    registry: &'a Registry,
}

impl<'a> Copies<'a> {
    /// Every vehicle copy this game has, as [`vehicles`] lists them.
    pub(crate) fn vehicles(&self) -> impl Iterator<Item = (EntityId, u128, bool)> + 'a {
        made_in_place(&self.registry.vehicles)
    }

    /// Every ped copy, as [`peds`] lists them.
    pub(crate) fn peds(&self) -> impl Iterator<Item = (EntityId, u128, bool)> + 'a {
        made_in_place(&self.registry.peds)
    }

    /// Every stand-in that is made, with its player.
    pub(crate) fn stand_ins(&self) -> impl Iterator<Item = (PlayerId, u128)> + 'a {
        made_in_place(&self.registry.stand_ins).map(|(player, guid, _)| (player, guid))
    }

    /// The cars of the player's own this game keeps: never proposed, never removed.
    pub(crate) fn kept_cars(&self) -> impl Iterator<Item = u128> + 'a {
        self.registry.kept.iter().copied()
    }

    /// The places of what is being made: the stand-ins', then the ped copies', then the vehicle
    /// copies'.
    pub(crate) fn making(&self) -> impl Iterator<Item = [f32; 3]> + 'a {
        making_in_place(&self.registry.stand_ins)
            .chain(making_in_place(&self.registry.peds))
            .chain(making_in_place(&self.registry.vehicles))
    }
}

/// Read the copies in place under one lock; `none` when the registry cannot be read.
pub(crate) fn read_in_place<T>(none: T, reader: impl FnOnce(&Copies<'_>) -> T) -> T {
    read(none, |registry| reader(&Copies { registry }))
}

/// Read the registry; `none` when it cannot be read.
fn read<T>(none: T, read: impl FnOnce(&Registry) -> T) -> T {
    REGISTRY.lock().map_or(none, |registry| read(&registry))
}

fn write(write: impl FnOnce(&mut Registry)) {
    if let Ok(mut registry) = REGISTRY.lock() {
        write(&mut registry);
    }
}

/// The vehicles feature's entries: its copies, the stand-ins seated in them, the cars it keeps.
pub(crate) fn write_vehicles(
    copies: BTreeMap<EntityId, Entry>,
    riders: BTreeMap<PlayerId, (u128, i8)>,
    kept: Vec<u128>,
) {
    write(|registry| {
        registry.vehicles = copies;
        registry.riders = riders;
        registry.kept = kept;
    });
}

/// The vehicles feature's other players on a way into or out of a copy's seat
/// (`world/vehicles/ways`).
pub(crate) fn write_ways(players: Vec<PlayerId>) {
    write(|registry| registry.ways = players);
}

/// The players whose stand-ins are on the game's own way into or out of a copy's seat: the game's
/// own animation draws them, not their players' poses.
pub(crate) fn on_ways() -> Vec<PlayerId> {
    read(Vec::new(), |registry| registry.ways.clone())
}

/// The peds feature's entries.
pub(crate) fn write_peds(copies: BTreeMap<EntityId, Entry>) {
    write(|registry| registry.peds = copies);
}

/// The objects feature's entries: the copies that are made.
pub(crate) fn write_objects(copies: BTreeMap<EntityId, u128>) {
    write(|registry| registry.objects = copies);
}

/// The other players' stand-ins.
pub(crate) fn write_stand_ins(stand_ins: BTreeMap<PlayerId, Entry>) {
    write(|registry| registry.stand_ins = stand_ins);
}

/// The streets' word on the player's routing bucket: true when it has no population.
pub(crate) fn write_streets_empty(empty: bool) {
    write(|registry| registry.streets_empty = empty);
}

/// The fastenings' entries: the players whose stand-ins, and the entities whose copies, are
/// attached here (`world/others/fastened`).
pub(crate) fn write_fastened(subjects: Vec<u64>) {
    write(|registry| registry.fastened = subjects);
}

/// Whether shared entity `id`'s copy is attached to something here: what it is attached to moves
/// it, neither this game's physics nor the views.
pub(crate) fn entity_fastened(id: EntityId) -> bool {
    read(false, |registry| {
        registry.fastened.contains(&u64::from(id.get()))
    })
}

/// Whether this game holds its copy of `shared` where it is: no game simulates it now and one would
/// (`Shared::waits`), and nothing here carries it.
pub(crate) fn waits(shared: &romevi_session::entity::Shared) -> bool {
    shared.waits() && !entity_fastened(shared.id)
}

/// Whether `player`'s stand-in is attached to something here: it is not moved after its samples.
pub(crate) fn fastened(player: PlayerId) -> bool {
    read(false, |registry| registry.fastened.contains(&player.get()))
}

/// This game's entity for a shared vehicle, if it has its copy.
/// Whether the registry lists any entity of a server: a copy, a stand-in or a kept car.
pub(crate) fn any() -> bool {
    REGISTRY.lock().is_ok_and(|registry| {
        !registry.vehicles.is_empty()
            || !registry.peds.is_empty()
            || !registry.objects.is_empty()
            || !registry.stand_ins.is_empty()
            || !registry.kept.is_empty()
    })
}

pub(crate) fn vehicle(id: EntityId) -> Option<u128> {
    read(None, |registry| live(&registry.vehicles, &id))
}

/// The shared vehicle a game entity is the copy of.
pub(crate) fn vehicle_of(guid: u128) -> Option<EntityId> {
    read(None, |registry| {
        registry
            .vehicles
            .iter()
            .find(|(_, entry)| entry.live == Some(guid))
            .map(|(id, _)| *id)
    })
}

/// Every vehicle copy this game has: the shared vehicle, this game's entity, and whether this
/// game simulates it. Test-only: the reference the copies are checked against.
#[cfg(test)]
pub(crate) fn vehicles() -> Vec<(EntityId, u128, bool)> {
    read(Vec::new(), |registry| made(&registry.vehicles))
}

/// The places of the vehicle copies being made. Test-only: the reference [`Copies::making`] is
/// checked against.
#[cfg(test)]
pub(crate) fn vehicles_making() -> Vec<[f32; 3]> {
    read(Vec::new(), |registry| making(&registry.vehicles))
}

/// The cars of the player's own this game keeps: never proposed, never removed. Test-only: the
/// reference [`Copies::kept_cars`] is checked against.
#[cfg(test)]
pub(crate) fn kept_cars() -> Vec<u128> {
    read(Vec::new(), |registry| registry.kept.clone())
}

/// Where `player`'s stand-in sits, when it sits in a copy of a shared vehicle.
pub(crate) fn rider(player: PlayerId) -> Option<(u128, i8)> {
    read(None, |registry| registry.riders.get(&player).copied())
}

/// This game's ped for a shared one, if it has its copy.
pub(crate) fn ped(id: EntityId) -> Option<u128> {
    read(None, |registry| live(&registry.peds, &id))
}

/// Every ped copy: the shared ped, this game's ped, and whether this game simulates it.
pub(crate) fn peds() -> Vec<(EntityId, u128, bool)> {
    read(Vec::new(), |registry| made(&registry.peds))
}

/// The places of the ped copies being made. Test-only: the reference [`Copies::making`] is
/// checked against.
#[cfg(test)]
pub(crate) fn peds_making() -> Vec<[f32; 3]> {
    read(Vec::new(), |registry| making(&registry.peds))
}

/// This game's object for a shared one, if it has its copy.
pub(crate) fn object(id: EntityId) -> Option<u128> {
    read(None, |registry| registry.objects.get(&id).copied())
}

/// Every copy of a shared object that is made.
pub(crate) fn objects() -> Vec<(EntityId, u128)> {
    read(Vec::new(), |registry| {
        registry
            .objects
            .iter()
            .map(|(id, guid)| (*id, *guid))
            .collect()
    })
}

/// A player's stand-in, if it is made.
pub(crate) fn stand_in(player: PlayerId) -> Option<u128> {
    read(None, |registry| live(&registry.stand_ins, &player))
}

/// Every stand-in that is made, with its player. Test-only: the reference [`Copies::stand_ins`]
/// is checked against.
#[cfg(test)]
pub(crate) fn stand_ins() -> Vec<(PlayerId, u128)> {
    read(Vec::new(), |registry| {
        made(&registry.stand_ins)
            .into_iter()
            .map(|(player, guid, _)| (player, guid))
            .collect()
    })
}

/// The places of the stand-ins whose ped or car is being made. Test-only: the reference
/// [`Copies::making`] is checked against.
#[cfg(test)]
pub(crate) fn stand_ins_making() -> Vec<[f32; 3]> {
    read(Vec::new(), |registry| making(&registry.stand_ins))
}

/// Whether the server said the player's routing bucket has no population: the game spawns
/// none (`crate::world::spawn` holds every density at 0).
pub(crate) fn streets_empty() -> bool {
    read(false, |registry| registry.streets_empty)
}

/// The server's id of what this game's entity `guid` stands for: a player's for a stand-in, a
/// shared entity's for a copy; none for the game's own.
pub(crate) fn shared_of(guid: u128) -> Option<u64> {
    read(None, |registry| {
        let player = registry
            .stand_ins
            .iter()
            .find(|(_, entry)| entry.live == Some(guid))
            .map(|(player, _)| player.get());
        let copy = |copies: &BTreeMap<EntityId, Entry>| {
            copies
                .iter()
                .find(|(_, entry)| entry.live == Some(guid))
                .map(|(id, _)| u64::from(id.get()))
        };
        let object = || {
            registry
                .objects
                .iter()
                .find(|(_, live)| **live == guid)
                .map(|(id, _)| u64::from(id.get()))
        };
        player
            .or_else(|| copy(&registry.vehicles))
            .or_else(|| copy(&registry.peds))
            .or_else(object)
    })
}

/// This game's entity for a shared one (a vehicle, ped or object), if it has its copy.
pub(crate) fn shared_local(id: romevi_session::entity::EntityId) -> Option<u128> {
    registry::vehicle(id)
        .or_else(|| registry::ped(id))
        .or_else(|| registry::object(id))
        .inspect(|guid| hand_out(*guid))
}

/// This player's id on the server, while online.
fn me() -> Option<romevi_session::PlayerId> {
    match crate::platform::session::current()?.status() {
        crate::platform::session::Status::Online { player } => {
            Some(romevi_session::PlayerId::new(player))
        }
        _ => None,
    }
}

/// The ped this game shows for a player: the local player's own, or another's stand-in.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn player_ped(image: &Image, player: u64) -> Option<u128> {
    let id = romevi_session::PlayerId::new(player);
    if Some(id) == me() {
        // SAFETY: the caller's promise.
        let ped = unsafe { run(image, native!("PLAYER_PED_ID"), &[]) }.ok()?;
        let guid = ped.first()?.as_str()?;
        return u128::from_str_radix(guid, 16)
            .ok()
            .filter(|guid| *guid != 0)
            .inspect(|guid| hand_out(*guid));
    }
    registry::stand_in(id).inspect(|guid| hand_out(*guid))
}

/// The API objects among an in-game function's arguments become this game's handles for them,
/// or nothing when it does not have them (`romevi_session::native_args::resolve_arguments`).
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn arrive(image: &Image, args: &mut [Value]) {
    // SAFETY: the caller's promise.
    romevi_session::native_args::resolve_arguments(args, &shared_local, &|player| unsafe {
        player_ped(image, player)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::entity::ENTITY_BASE;

    /// The `n`th shared entity's id (ids start at the session's entity base).
    fn id(n: u32) -> EntityId {
        EntityId::new(u64::from(ENTITY_BASE + n)).unwrap()
    }

    fn entry(live: Option<u128>, simulating: bool, making: Option<[f32; 3]>) -> Entry {
        Entry {
            live,
            simulating,
            making,
        }
    }

    fn sample() -> BTreeMap<EntityId, Entry> {
        BTreeMap::from([
            (id(3), entry(Some(0x30), true, None)),
            (id(1), entry(Some(0x10), false, None)),
            (id(2), entry(None, false, Some([1.0, 2.0, 3.0]))),
            (id(4), entry(None, false, None)),
        ])
    }

    #[test]
    fn a_copy_s_entity_is_found_by_its_server_id_once_it_is_made() {
        let entries = sample();
        assert_eq!(live(&entries, &id(1)), Some(0x10));
        assert_eq!(live(&entries, &id(2)), None);
        assert_eq!(live(&entries, &id(9)), None);
    }

    #[test]
    fn the_made_copies_are_listed_in_server_id_order_with_who_simulates_them() {
        assert_eq!(
            made(&sample()),
            vec![(id(1), 0x10, false), (id(3), 0x30, true)]
        );
    }

    #[test]
    fn only_the_copies_being_made_give_their_places() {
        assert_eq!(making(&sample()), vec![[1.0, 2.0, 3.0]]);
    }

    #[test]
    fn a_new_registry_has_no_copies() {
        let registry = Registry::new();
        assert!(registry.vehicles.is_empty() && registry.peds.is_empty());
        assert!(registry.objects.is_empty() && registry.stand_ins.is_empty());
        assert!(registry.riders.is_empty() && registry.kept.is_empty());
        assert!(!registry.streets_empty);
    }

    /// A registry with copies of every kind, some made and some being made.
    fn filled() -> Registry {
        let player = |n| PlayerId::new(n);
        Registry {
            vehicles: sample(),
            peds: BTreeMap::from([
                (id(5), entry(Some(0x55), true, None)),
                (id(6), entry(None, false, Some([7.0, 8.0, 9.0]))),
                (id(7), entry(Some(0x57), false, None)),
            ]),
            objects: BTreeMap::from([(id(8), 0x88)]),
            stand_ins: BTreeMap::from([
                (player(2), entry(Some(0x72), false, None)),
                (player(3), entry(None, false, Some([4.0, 5.0, 6.0]))),
                (player(4), entry(Some(0x74), false, Some([0.5, 0.5, 0.5]))),
            ]),
            riders: BTreeMap::new(),
            ways: Vec::new(),
            kept: vec![0x50, 0x51],
            streets_empty: false,
            fastened: Vec::new(),
        }
    }

    /// The lists the streets and the hits built each frame, from the old list builders (kept as
    /// the test-only reference), equal what the in-place read gives: the same items, in the same
    /// order.
    #[test]
    fn the_in_place_read_gives_what_the_list_builders_gave() {
        for registry in [filled(), Registry::new()] {
            let copies = Copies {
                registry: &registry,
            };
            assert_eq!(
                copies.vehicles().collect::<Vec<_>>(),
                made(&registry.vehicles)
            );
            assert_eq!(copies.peds().collect::<Vec<_>>(), made(&registry.peds));
            let stand_ins: Vec<_> = made(&registry.stand_ins)
                .into_iter()
                .map(|(player, guid, _)| (player, guid))
                .collect();
            assert_eq!(copies.stand_ins().collect::<Vec<_>>(), stand_ins);
            assert_eq!(copies.kept_cars().collect::<Vec<_>>(), registry.kept);
            // The streets' places: the stand-ins', then the peds', then the vehicles'.
            let mut places = making(&registry.stand_ins);
            places.extend(making(&registry.peds));
            places.extend(making(&registry.vehicles));
            assert_eq!(copies.making().collect::<Vec<_>>(), places);
        }
        assert_eq!(
            Copies {
                registry: &filled()
            }
            .making()
            .count(),
            4
        );
    }

    /// The one test that goes through the shared registry: each feature's write replaces its own
    /// entries only, and the readers give them back.
    #[test]
    fn each_feature_writes_its_own_entries_and_the_others_read_them() {
        let player = PlayerId::new(7);
        write_vehicles(sample(), BTreeMap::from([(player, (0x10, -1))]), vec![0x50]);
        write_peds(BTreeMap::from([(id(5), entry(Some(0x55), true, None))]));
        write_objects(BTreeMap::from([(id(6), 0x66)]));
        write_stand_ins(BTreeMap::from([(
            player,
            entry(Some(0x77), false, Some([4.0, 5.0, 6.0])),
        )]));

        assert_eq!(vehicle(id(3)), Some(0x30));
        assert_eq!(vehicle_of(0x30), Some(id(3)));
        assert_eq!(vehicle_of(0x55), None);
        assert_eq!(vehicles(), vec![(id(1), 0x10, false), (id(3), 0x30, true)]);
        assert_eq!(vehicles_making(), vec![[1.0, 2.0, 3.0]]);
        assert_eq!(kept_cars(), vec![0x50]);
        assert_eq!(rider(player), Some((0x10, -1)));
        assert_eq!(ped(id(5)), Some(0x55));
        assert_eq!(ped(id(3)), None);
        assert_eq!(peds(), vec![(id(5), 0x55, true)]);
        assert!(peds_making().is_empty());
        assert_eq!(object(id(6)), Some(0x66));
        assert_eq!(stand_in(player), Some(0x77));
        assert_eq!(stand_ins(), vec![(player, 0x77)]);
        assert_eq!(stand_ins_making(), vec![[4.0, 5.0, 6.0]]);
        // The in-place read, under one lock, gives what the builders gave (each built under its
        // own lock, before the in-place read takes it).
        let built = (vehicles(), peds(), stand_ins(), kept_cars());
        let places = [stand_ins_making(), peds_making(), vehicles_making()].concat();
        let in_place = read_in_place(None, |copies| {
            Some((
                (
                    copies.vehicles().collect::<Vec<_>>(),
                    copies.peds().collect::<Vec<_>>(),
                    copies.stand_ins().collect::<Vec<_>>(),
                    copies.kept_cars().collect::<Vec<_>>(),
                ),
                copies.making().collect::<Vec<_>>(),
            ))
        });
        assert_eq!(in_place, Some((built, places)));
        write_streets_empty(true);
        assert!(streets_empty());

        // The peds' next write leaves the vehicles' entries alone.
        write_peds(BTreeMap::new());
        assert_eq!(ped(id(5)), None);
        assert_eq!(vehicle(id(3)), Some(0x30));
        assert!(streets_empty());
    }
}
