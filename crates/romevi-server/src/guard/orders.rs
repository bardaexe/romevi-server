// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What an order to a player's game does to the player, for the anti-cheat: whatever a resource
//! or a rule does to someone reaches their game as an order, so reading the orders covers every
//! action of the script API with no work of its own. A new kind of order does not compile until
//! it is given its place here.
use std::collections::BTreeSet;

use romevi_guard_api::Fact;
use romevi_guard_api::facts::{Asked, effect};
use romevi_session::Order;
use romevi_session::entity::{EntityId, player_flag};
use romevi_session::order::Claim;

use super::holds::Key;

/// How long the effect of one order goes on by itself: until the game has carried it out and
/// what it set in motion is over.
pub(crate) const LASTS_MS: u32 = 5000;

/// What an order means for its player.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Meaning {
    /// Something happened just now.
    Fact(Fact),
    /// Something goes on from now, with these effects (none: it is over).
    Holds(Key, u32),
}

/// What `effects` just had on a player, at `place` when they were put somewhere.
pub(crate) fn expected(effects: u32, place: Option<[f32; 3]>) -> Fact {
    Fact::Expected {
        effects,
        lasts_ms: LASTS_MS,
        place,
    }
}

/// What an order is to its player.
enum Kind {
    /// It does something to them now.
    Does,
    /// It begins or ends something that goes on.
    Goes,
    /// It answers what their game asked.
    Answers,
    /// It is about others, or changes nothing about them.
    Nothing,
}

/// Every order's kind: a new one has to be given its own here.
fn kind(order: &Order) -> Kind {
    match order {
        Order::Spawn(_)
        | Order::Teleport(_)
        | Order::GiveWeapon(_)
        | Order::TakeWeapon(_)
        | Order::WeaponAttachments(_)
        | Order::Armour(_)
        | Order::Money(_)
        | Order::Ammo(_)
        | Order::Look(_)
        | Order::AttributeRanks(_)
        | Order::SeatOrder(_)
        | Order::Explosion(_)
        | Order::Fire(_)
        | Order::Animation(_)
        | Order::PassThrough(_)
        | Order::InteriorSet(_)
        | Order::MapPart(_)
        | Order::SceneryHide(_)
        | Order::MapObjects(_)
        | Order::ParticlePlay(_)
        | Order::ParticlesPut(_)
        | Order::Damage(_) => Kind::Does,
        Order::Condition(_) | Order::Spectate(_) => Kind::Goes,
        Order::Refused(_)
        | Order::BlastRefused(_)
        | Order::Proposal(_)
        | Order::Seat(_)
        | Order::Pickup(_)
        | Order::StreetAnswer(_)
        | Order::EventAnswer(_)
        | Order::EventEntities(_) => Kind::Answers,
        // Carries and attachments are told to every game: see `moved`.
        Order::Carries(_)
        | Order::Fastened(_)
        | Order::World(_)
        | Order::Features(_)
        | Order::SpawnTaken(_)
        | Order::SpawnHeld(_)
        | Order::Projectile(_)
        | Order::FireOut(_)
        | Order::Relationships(_)
        | Order::Streets(_)
        | Order::Appearances(_)
        | Order::FlightRecord(_)
        | Order::Phone(_)
        | Order::PhonePicture(_)
        | Order::LookPreview(_)
        | Order::Looks(_)
        | Order::BlipPut(_)
        | Order::BlipMove(_)
        | Order::BlipDrop(_)
        | Order::MarkerPut(_)
        | Order::MarkerDrop(_)
        | Order::MarksClear(_)
        | Order::VehicleLooks(_)
        | Order::VehicleParts(_)
        | Order::Station(_)
        | Order::Sits(_)
        | Order::PhoneModels(_)
        | Order::Photo(_)
        | Order::Record(_)
        | Order::RecordStop(_)
        | Order::Model(_)
        | Order::MapBounds(_)
        | Order::Unlocks(_)
        | Order::PedLooks(_)
        | Order::PedFights(_)
        | Order::TextureReplacements(_)
        | Order::VoiceEffects(_)
        | Order::ParticlesStop(_)
        | Order::Tank(_)
        | Order::WorldEvents(_)
        | Order::EventEnd(_)
        | Order::Spared(_) => Kind::Nothing,
    }
}

/// What `order`, sent to `player`'s game, means for them.
pub(crate) fn meaning(player: u64, order: &Order) -> Vec<Meaning> {
    match kind(order) {
        Kind::Does => does(player, order).map(Meaning::Fact).into_iter().collect(),
        Kind::Goes => goes_on(order),
        Kind::Answers => answers(order).into_iter().map(Meaning::Fact).collect(),
        Kind::Nothing => Vec::new(),
    }
}

/// What a spawn gives and sets: all but how the player fights and what they own.
const SPAWNED: u32 = effect::MOVES
    | effect::HEALTH
    | effect::ARMOUR
    | effect::VISIBLE
    | effect::MODEL
    | effect::WEAPON
    | effect::AMMO;

/// An order that does something now ([`Kind::Does`]): to `player`, or to someone else (none).
fn does(player: u64, order: &Order) -> Option<Fact> {
    let (effects, place) = match order {
        Order::Spawn(spawn) => (
            SPAWNED,
            Some([spawn.x, spawn.y, spawn.z].map(|axis| axis as f32)),
        ),
        Order::Teleport(teleport) => (effect::MOVES, Some(teleport.position)),
        Order::GiveWeapon(_) | Order::TakeWeapon(_) => (effect::WEAPON | effect::AMMO, None),
        Order::WeaponAttachments(_) => (effect::WEAPON, None),
        Order::Armour(_) => (effect::ARMOUR, None),
        Order::Money(_) => (effect::MONEY, None),
        Order::Ammo(_) => (effect::AMMO, None),
        Order::Look(_) => (effect::MODEL, None),
        Order::AttributeRanks(_) => (effect::VELOCITY | effect::HEALTH, None),
        Order::SeatOrder(_) => (effect::MOVES | effect::VEHICLE, None),
        // What blows up near a player throws them about.
        Order::Explosion(explosion) => (effect::VELOCITY, Some(explosion.at)),
        Order::Fire(fire) if fire.player == player => (effect::HEALTH, None),
        Order::Animation(animation) if animation.player == player => {
            (effect::MOVES | effect::VELOCITY, None)
        }
        Order::Damage(damage) if damage.target == player => {
            // Without an amount, a resource set their health.
            if damage.damage != 0.0 || damage.dead {
                return Some(Fact::Harm {
                    attacker: damage.attacker,
                    weapon: damage.weapon,
                    amount: damage.damage,
                    health: damage.health,
                    died: damage.dead,
                    bone: damage.bone,
                });
            }
            (effect::HEALTH, None)
        }
        // Some of the game's effects are a fire.
        Order::ParticlePlay(play) => (effect::HEALTH, Some(play.position)),
        Order::ParticlesPut(_) => (effect::HEALTH, None),
        Order::Fire(_) | Order::Animation(_) | Order::Damage(_) => return None,
        // What stood in their way may be gone.
        _ => (effect::COLLISION, None),
    };
    Some(expected(effects, place))
}

/// An order that begins or ends something ([`Kind::Goes`]).
fn goes_on(order: &Order) -> Vec<Meaning> {
    let while_on =
        |key: Key, on: bool, effects: u32| Meaning::Holds(key, if on { effects } else { 0 });
    match order {
        Order::Condition(condition) => {
            let is = |bit| condition.flags & bit != 0;
            let unhurt = effect::INVINCIBLE | effect::HEALTH;
            vec![
                while_on(Key::Invincible, is(player_flag::INVINCIBLE), unhurt),
                while_on(Key::Frozen, is(player_flag::FROZEN), effect::FROZEN),
            ]
        }
        Order::Spectate(spectate) => vec![while_on(
            Key::Spectating,
            spectate.on,
            effect::CAMERA | effect::VISIBLE | effect::FROZEN | effect::INVINCIBLE,
        )],
        _ => Vec::new(),
    }
}

/// An answer to a game ([`Kind::Answers`]), when it refuses something.
fn answers(order: &Order) -> Vec<Fact> {
    let answered = |what, target, code| Fact::Answered { what, target, code };
    let one = match order {
        Order::Refused(refused) => answered(Asked::Hit, refused.target, refused.code),
        Order::BlastRefused(refused) => {
            let what = match refused.claim {
                Claim::Explosion => Asked::Explosion,
                Claim::Projectile => Asked::Projectile,
                Claim::Fire => Asked::Fire,
            };
            answered(what, refused.id, refused.code)
        }
        Order::Proposal(answer) if answer.code != 0 => {
            answered(Asked::Vehicle, u64::from(answer.reference), answer.code)
        }
        Order::Seat(answer) if !answer.granted => {
            answered(Asked::Seat, u64::from(answer.entity), answer.code)
        }
        Order::Pickup(answer) if !answer.granted => {
            answered(Asked::Pickup, u64::from(answer.entity), answer.code)
        }
        Order::StreetAnswer(answer) => {
            let refused = answer.refused.iter();
            return refused
                .map(|(reference, code)| answered(Asked::Street, u64::from(*reference), *code))
                .collect();
        }
        _ => return Vec::new(),
    };
    vec![one]
}

/// Who is moved by another now, and how, when `order` (to every game) says so: those carried, or
/// those attached to something.
pub(crate) fn moved(order: &Order) -> Option<(Key, BTreeSet<u64>)> {
    match order {
        Order::Carries(carries) => {
            let carried = carries.pairs.iter().map(|(_, carried)| *carried);
            Some((Key::Carried, carried.collect()))
        }
        Order::Fastened(fastened) => {
            // Entities are fastened too: only the players among them are moved players.
            let attached = fastened.all.iter().map(|fastening| fastening.subject);
            let players = attached.filter(|subject| EntityId::new(*subject).is_none());
            Some((Key::Attached, players.collect()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::order::{Carries, Condition, Damage, Refused, Teleport};

    #[test]
    fn a_teleport_says_where_and_damage_only_whom_it_hurts() {
        let position = [1.0, 2.0, 3.0];
        let order = Order::Teleport(Teleport {
            position,
            heading: None,
        });
        assert_eq!(
            meaning(1, &order),
            [Meaning::Fact(expected(effect::MOVES, Some(position)))]
        );
        let order = Order::Damage(Damage {
            target: 2,
            attacker: 1,
            weapon: 3,
            damage: 4.0,
            health: 5.0,
            dead: false,
            bone: 6,
            cause: None,
            armour: None,
        });
        assert!(meaning(1, &order).is_empty(), "the shooter's own copy");
        assert!(matches!(
            meaning(2, &order)[..],
            [Meaning::Fact(Fact::Harm { attacker: 1, .. })]
        ));
    }

    #[test]
    fn being_invincible_goes_on_until_it_is_taken_back() {
        let effects = |flags| {
            let order = Order::Condition(Condition { flags });
            meaning(1, &order)
                .into_iter()
                .map(|meaning| match meaning {
                    Meaning::Holds(key, effects) => (key, effects != 0),
                    Meaning::Fact(_) => unreachable!(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            effects(player_flag::INVINCIBLE),
            [(Key::Invincible, true), (Key::Frozen, false)]
        );
        assert_eq!(effects(0), [(Key::Invincible, false), (Key::Frozen, false)]);
    }

    #[test]
    fn a_refusal_is_told_with_its_code_and_a_carry_by_its_list() {
        let order = Order::Refused(Refused { target: 2, code: 4 });
        let answer = Fact::Answered {
            what: Asked::Hit,
            target: 2,
            code: 4,
        };
        assert_eq!(meaning(1, &order), [Meaning::Fact(answer)]);
        let order = Order::Carries(Carries {
            pairs: vec![(1, 2), (3, 4)],
        });
        let carried = Some((Key::Carried, BTreeSet::from([2, 4])));
        assert_eq!(moved(&order), carried);
        assert!(meaning(2, &order).is_empty());
    }
}
