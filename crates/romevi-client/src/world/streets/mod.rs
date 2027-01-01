// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets, this game's side (phase 5). The server decides (`romevi-server`
//! `streets.rs`); this game's own population fills the streets, and the server shares it.
//!
//! - **Cells.** The server tells this game which cells of the map it populates
//!   (the order `streets`). Until it does, or while it says the streets are not shared (`on`
//!   false), the game's population is its own, as before phase 5.
//! - **Finding the population.** Every census of the game's pools (`crate::game::census`, every
//!   250 ms) lists the game's live vehicles and peds, read from memory. Only the game's own
//!   ambient population is considered: population types 2 to 5 (`romevi_game::pools::ambient`),
//!   never the player's ped, car or last car, the cars the player kept, the copies of shared
//!   entities or other players' stand-ins (all by address), nor anything
//!   `IS_ENTITY_A_MISSION_ENTITY` says a script owns. An entity is dealt with once two censuses
//!   in a row found it. Nothing is searched for with natives (`GET_CLOSEST_*`), and a census that
//!   does not add up is not used.
//! - **Proposals.** Parked and empty cars are proposed like any other, a car with every seat's
//!   occupant (`GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS`, `GET_PED_IN_VEHICLE_SEAT`, each occupant
//!   matched to the census); a car someone not of the population sits in is left alone. A car
//!   nobody sits in, with its engine off and at rest, is proposed parked (`status::PARKED`).
//!   What is within [`look::REACH`] in this game's own cells is proposed (`street.propose`, nearest
//!   first, a car and its people in the same one); what is in a cell another game populates is
//!   deleted once a copy of the same lane (a pedestrian, a car that drives, a parked car) is made
//!   in that cell here, or after [`cover::COPY_WAIT`]: the other game's copies stand for it there,
//!   and the street does not empty while they come.
//! - **Cars that drive themselves.** A car nobody sits in that moves is the game's traffic before
//!   it got a driver: never proposed (the server refuses it as driverless). One that stays so near
//!   the player is told in the log, never deleted: the game may still have work that points at
//!   it (someone about to get in), and its population takes it away itself ([`ghosts`]).
//! - **Deleting.** No car is deleted where it is found to go: every one (an empty bucket's, a
//!   double, a refusal, one accepted and never listed) is queued with its people ([`leaving`]).
//!   It goes once it hangs on nothing, nothing hangs on it and nobody near gets into a vehicle
//!   (and, for its first [`leaving::CLEAR_WAIT`], nobody is close; [`holding`] reads what is
//!   around it), at most [`leaving::LEAVING_PER_LOOK`] cars a look; one held stays queued (the
//!   game crashed when a car was deleted while someone near was getting in). A pedestrian on
//!   foot goes at once. A deletion is checked at the next census a second on: one still there is made
//!   the framework's (`SET_ENTITY_AS_MISSION_ENTITY`) and deleted again; one still there after
//!   that is left alone, and counted in the log. Nothing within [`tick::MAKING_REACH`] of a stand-in
//!   or copy being made is dealt with (the game may have its entity before it is the
//!   framework's), and a deletion that is the framework's own by its check is dropped.
//! - **Answers.** The order `streetAnswer`: an accepted one becomes the copy of the shared entity
//!   once the views list it (`vehicles::adopt`, `peds::adopt`), and from then on it is like any
//!   copy. One refused by a resource (`SetStreetModelAllowed`, `romevi:streetEntity`) goes at
//!   once (a car once nothing holds on to it); one refused as a double, as not this game's or
//!   over the limits goes once a copy stands for it, as above (its people with a car); one
//!   refused for another reason stays this game's own, and is not proposed again for a while. One the census no longer finds is forgotten.
//! - **Lost copies.** A copy this game simulates that the game removed, or could not make, is
//!   made again, and the server is told (`entity.lost`, `crate::game::making::lost`): another
//!   game takes it over.
//! - **An empty routing bucket** (`registry::streets_empty`): the game spawns nothing
//!   (`crate::world::spawn`), and every census sweeps away what its own population had made, by
//!   the same rules: only what is proven the game's ambient population, never what the server,
//!   a resource or the framework made, nor anything shared.
//! - **Places kept clear** (the order `streets`' field `clear`, [`clear`]): every census, the
//!   game's own pedestrians on foot that two censuses agree on and that stand in a place a
//!   resource keeps clear are deleted at once, by the same proof and the same way as an empty
//!   bucket's sweep, whether the streets are shared or not; one in a vehicle, a script's, a
//!   player's or the framework's is never touched. The server refuses such a pedestrian's
//!   proposal too, and takes the streets' own out of the world there.
//! - **Appearance.** A proposal carries how the entity looks: a pedestrian's outfit
//!   (`_GET_EQUIPPED_OUTFIT_FOR_PED`), a car's dirt (`GET_VEHICLE_DIRT_LEVEL`) and its plate
//!   (read in memory: no native gives it, `romevi_game::entities::number_plate`). The other games
//!   ask for a pedestrian's (`street.appearance`, answered with the order `appearances`) for
//!   each copy they make, and give it to the copy once (`_SET_PRESET_OUTFIT_FOR_PED`, which takes
//!   only an outfit the game knows). A car's dirt and plate go in its vehicle's detail, which
//!   every game puts on its copy (`crate::world::vehicles`). Its colours, livery
//!   and parts are said by the game that simulates it (`crate::world::vehicles::parts`).
//! - **Traffic.** A street car's driver this game simulates is told to drive about
//!   (`TASK_VEHICLE_DRIVE_WANDER`) when it gets it, at about the speed the car had, and at the
//!   ordinary speed again once a fast car has stayed slow for a while ([`pace`]). A cyclist is
//!   not told ([`cyclists`]).
//! - **Telemetry.** The cells given, the answers, and the player dealing with the streets' own
//!   (getting into a street car, hurting a street pedestrian).
//! - **Refused at the source** (an experiment, off unless the developer switch
//!   `ROMEVI_POPULATION_AT_SOURCE` names a mode; [`source`]): the hooks on the game's creators
//!   (`romevi_game::hooks::population`) get a rule from what the streets know. `observe` only
//!   counts; `empty` also has the game not make its own population in an empty bucket or at a
//!   density of 0; `cells` also not in cells another game populates. The sweep, `cover`, the
//!   deletions and the density natives run as without it.
//! - **Routing buckets.** The player put in another bucket (the order `world` names it) is in
//!   another world: what the game kept as its own, the drivers it was told about and the street
//!   entities dealt with are the old bucket's, and are forgotten ([`moved`]). The server sends
//!   the new bucket's cells.
//!
//! To be confirmed in the game: the population types the census sees (the diagnostic logs
//! them), how the deletions look to the player, and whether a plain `DELETE_ENTITY` removes the
//! game's own (the log counts the ones that needed a second try), and whether the outfit the
//! getter reads is one the setter puts on (the log counts the outfits put on and refused); for
//! the places kept clear, that a plain delete removes the game's own pedestrians there, how their
//! vanishing at a place's edge looks, and whether the game keeps making new ones in it.

mod answers;
mod appearance;
mod clear;
mod cover;
mod cyclists;
mod deletions;
mod ghosts;
mod holding;
mod leave;
mod leaving;
mod look;
mod orders;
mod pace;
mod source;
mod state;
mod tick;

#[cfg(test)]
mod clear_tests;
#[cfg(test)]
mod cover_tests;
#[cfg(test)]
mod leaving_tests;
#[cfg(test)]
mod pace_tests;
#[cfg(test)]
mod tests;

pub(crate) use appearance::looks_as_it_does;
pub(crate) use leave::{holds, leave};
pub(crate) use look::described;
pub(crate) use orders::{clear, moved, orders, requests};
pub(crate) use state::guid as guid_of;
pub(crate) use tick::{framework_known, tick};
