// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds that resources create (phase 4 of `docs/design/SERVER-AUTHORITY.md`), the server's side.
//! They are registry entities (`crate::world::entities`), simulated by a nearby player's game; what the
//! server decides of them travels in the views ([`PedDetail`]): weapon, relationship group,
//! invincibility, and the task a resource gave, which the simulating game runs.
//!
//! - **Creation and limits.** A resource has at most `resource_entity_limit` entities (1024)
//!   and `resource_ped_limit` peds (128) in the world at once; the server at most
//!   `entities::MAX_ENTITIES`. What a resource made (vehicles, peds and objects) leaves with it
//!   when it stops, unless it keeps it by its orphan mode (2, set with `SetEntityOrphanMode`).
//! - **The dead.** A dead ped lies there for the owner's `ped_dead_remove_seconds` (60; 0 for
//!   ever), then leaves the world (`entityRemoved` with reason `dead`), unless a resource keeps
//!   it by its orphan mode.
//! - **Tasks.** Each task a resource gives raises the ped's task number; the simulating game
//!   starts it, and says when it ended (`ped.task`), which resources hear as
//!   `romevi:pedTaskEnded` `{ped, task, number}`. A new simulator starts the current task
//!   unless it ended. Getting into a vehicle takes the seat at once (the server's decision);
//!   getting out gives it up.
//! - **Hits.** A player's hit on a ped, and a ped's hit (claimed by the game that simulates it)
//!   on a player or a ped, are judged by phase 1's rule (`crate::world::fights`), the ped's own
//!   positions kept by the server's clock. The damage is the weapon table's share of the ped's
//!   maximum health. The ped's armour takes it first, as a player's (`fights::deal`), and the
//!   rest comes off its health. The server lowers the armour and health it keeps and orders the
//!   simulating game, the claimant's and every game that has the ped in view (the order `damage`
//!   with the ped's id as `target`, and its armour). Resources hear `romevi:pedDamaged` `{ped,
//!   attacker, weapon, damage, health, armourDamage, armour, bone, part}` and, at zero,
//!   `romevi:pedDied` `{ped, killer, weapon, bone, part}` (the killing blow's bone, and the
//!   part the server names from it); a death takes the armour. A death in the ped's own game (a
//!   fall, a fight between its peds, an explosion) is told the same way, the killer being the
//!   last to hurt it within the kill credit. An invincible ped refuses every hit
//!   (code 10).
//! - **Reviving.** A resource brings a dead ped back (`ped:Revive`): its health given (or its
//!   maximum), no armour, standing (a new task), and nobody's to credit for its next death.
//!   Every game that shows it makes its copy again, alive. Resources hear `romevi:pedRevived`
//!   `{ped}`.
//! - **Relationship groups.** Resources add groups (by name, or one of the game's own by its
//!   hash, kept with an empty name) and set how each feels about another (0 companion to 5
//!   hate). A feeling is the resource's that set it: another resource's change of it is refused,
//!   and it goes when its resource stops. The whole table goes to every game when it changes,
//!   also when it became empty, and when a push stream opens (the order `relationships`
//!   `{groups: {hash: name}, relations: [[relation, group, other], ...]}`); a game puts back
//!   what it applied once it is not in the table. Players are in the game's `PLAYER` group;
//!   the group of other players' stand-ins (`romevi_other_players`) is the games' own and
//!   refused.
//! - **Falls and fight styles.** A resource's fall (`ped:KnockDown`) goes to the game that simulates
//!   the ped, which lets it fall and tells the others with its reports that it lies; it is no task,
//!   so the task goes on once it is up. The server refuses a fall of a dead or seated ped, of one
//!   still down, and of one whose simulating game did not say it can (`ped.support`). A fight style
//!   is kept with the ped; every game that said `ped.support` gives it to its copy.
//!
//! Here: the looks resources give peds (`looks`), the relationship groups (`relations`), hits on peds and their deaths (`damage`),
//! why a fall is refused (`fights`) and
//! the events of resource-made entities (`events`); the `World` methods are `world::rules::peds`.
mod damage;
mod events;
mod fights;
pub(crate) mod looks;
mod relations;
#[cfg(test)]
mod relations_tests;

pub(crate) use damage::{Blow, credited, died_event, fighter, invincible, shoot, source};
pub(crate) use events::{created, left_vehicle, revived};
pub(crate) use fights::{GET_UP_ALLOWANCE, NoFall};
pub(crate) use relations::{FeelingRefusal, Relations};

pub(crate) const PED_DAMAGED: &str = "romevi:pedDamaged";
pub(crate) const PED_DIED: &str = "romevi:pedDied";
/// To resources: a dead ped lives again (`ped:Revive`).
pub(crate) const PED_REVIVED: &str = "romevi:pedRevived";
pub(crate) const TASK_ENDED: &str = "romevi:pedTaskEnded";
/// To resources: a ped gave up its seat in a vehicle.
pub(crate) const PED_LEFT_VEHICLE: &str = "romevi:pedLeftVehicle";
pub(crate) const CREATED: &str = "romevi:entityCreated";
/// The most relationship groups resources add, and the most relations they set.
pub(crate) const MAX_GROUPS: usize = 256;
pub(crate) const MAX_RELATIONS: usize = 4096;
/// The longest group name.
pub(crate) const MAX_GROUP_NAME: usize = 64;
