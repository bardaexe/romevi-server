---
title: Fights and damage
description: How the server referees hits between players, the weapon table, and the rules a resource sets.
audience: developers
order: 11
section: The shared world
---

# Fights and damage

The server is the referee. A player's game reports each shot or blow and what it hit; the
server judges it, takes the damage from its weapon table, applies your rules, lowers the health
it keeps, and orders every game concerned to show it. **A game never names an amount.**

## How a hit is judged

- The server checks the hit against where the target was **when the shooter saw it**, looking
  back at most `hit_rewind_ms` (200 ms by default, at most 1000). A shooter on a slow
  connection is not punished for it, within that limit.
- It checks that the hit point was near the target then, that the shot's ray passed near it and
  left near the shooter, that a blow landed within reach (fists and melee: 3.5 m), and that no
  game shoots more than 30 times a second.
- Walls are not checked. These are sanity checks, not anti-cheat.

At zero health the player is dead until a resource spawns them again.

## The weapon table

Each hit takes points off a 100-point health bar, scaled to the victim's own maximum:

| Weapon | Points | Weapon | Points |
| --- | --- | --- | --- |
| Unarmed | 8 | Tactical rifle | 30 |
| Melee | 20 | Sniper | 90 |
| Pistol | 25 | Machine gun | 22 |
| Revolver | 45 | Launcher | 100 |
| SMG | 18 | Thrown | 50 |
| Shotgun | 60 | Special | 30 |
| Assault rifle | 25 | Unknown weapon | 20 |

## Your rules

| Function | What it does |
| --- | --- |
| [`SetWeaponDamage(weapon, points)`](ref:function/SetWeaponDamage) | A weapon's damage in points of 100 (0 to 1000). `nil` goes back to the table. `weapon` is its key or its `WEAPONSPEC_` name |
| [`SetFriendlyFire(enabled)`](ref:function/SetFriendlyFire) | Whether players on the same team hurt each other. On by default |
| [`SetPlayerTeam(player, team)`](ref:function/SetPlayerTeam) | A player's team, by name. `nil` for none |
| [`AddSafeZone(name, x, y, z, radius)`](ref:function/AddSafeZone) | A circle on the ground (any height) where no one is hurt by a player and no one hurts one |
| [`RemoveSafeZone(name)`](ref:function/RemoveSafeZone) | Removes it |
| [`GetPlayerHealth(player)`](ref:function/GetPlayerHealth) | The health the server keeps, in the game's units |
| [`SetPlayerHealth(player, health)`](ref:function/SetPlayerHealth) | Sets it, at once (the game's units, at most the player's maximum). `0` kills (nobody's kill); a dead player is refused: spawn them instead |

```lua
-- Two teams, no friendly fire, a safe spawn, and a stronger revolver.
SetFriendlyFire(false)
AddSafeZone('spawn', -1020.0, -2730.0, 20.0, 15.0)
SetWeaponDamage(0x63900E61, 60)   -- a revolver's weapon key, from the arena example

AddEventHandler('playerJoining', function()
    SetPlayerTeam(source, (source % 2 == 0) and 'red' or 'blue')
end)
```

A rule belongs to the resource that set it last, and goes back to the default when that resource
stops: the weapon's damage to the table, friendly fire on, its teams and safe zones removed.
Rules set in its own `onResourceStop` handler are not taken.

The game knows a weapon by the hash of its `WEAPONSPEC_` name, not by GTA V's `WEAPON_` names:
`GetHashKey('WEAPONSPEC_PISTOL_SERVICE_DEFAULT')`. The list of GTA VI's weapon names is not in
these guides yet.

## What you hear

| Event | `source` | Data |
| --- | --- | --- |
| [`romevi:playerDamaged`](ref:event/romevi:playerDamaged) | the player hurt | `{attacker, weapon, damage, health, bone, part, cause}` |
| [`romevi:playerDied`](ref:event/romevi:playerDied) | the player who died | `{killer, weapon, bone, part}` |

- `attacker` is `nil` when nobody is blamed (an explosion or fire of nobody's).
- `cause` is `'explosion'` or `'fire'` for those, and absent for a hit.
- `killer` is the last player who hit them in the 10 seconds before, or `nil` when their own
  world killed them (a fall, drowning).
- `bone` and `part` say where the hit landed (next section). On a death they are the killing
  blow's.

```lua
AddEventHandler('romevi:playerDied', function(death)
    local player = source
    if death.killer and death.killer ~= player then
        print(('%s killed %s'):format(GetPlayerName(death.killer), GetPlayerName(player)))
    end
    SetTimeout(5000, function()
        SpawnPlayer(player, -1020.0, -2730.0, 20.0, 0.0)
    end)
end)
```

## Where a hit landed: `bone` and `part`

Every damage and every death tells you which bone of the victim was hit, and which part of the
body that bone belongs to.

- **`bone`** is the game's tag for the bone: the hash of the bone's name in GTA VI's ped
  skeleton, the same number `GetHashKey` gives for that name. `GetHashKey('SKEL_Head')` is
  `0x34C53E77`. It is `0` when no hit landed (an explosion, fire, a fall, a resource setting the
  health to 0) or when the game could not tell which bone it was.
- **`part`** is one of twelve names, so you need no tags at all. It is `nil` when the bone is `0`
  or not one of the skeleton's.

**The server names the part.** The shooter's game sends only the bone's tag; the server looks
the tag up in its own table of the skeleton's bones. A game never says which part it hit, so
it cannot claim a headshot the tag does not give.

| `part` | Bones |
| --- | --- |
| `head` | `SKEL_Head`, `SKEL_Jaw` |
| `neck` | `SKEL_Neck0` to `SKEL_Neck5` |
| `torso` | `SKEL_Spine_Root`, `SKEL_Spine0` to `SKEL_Spine6`, both clavicles |
| `pelvis` | `SKEL_Pelvis` |
| `leftArm`, `rightArm` | the upper arm and forearm of that side, and their roll bones |
| `leftHand`, `rightHand` | the hand and every finger bone of that side |
| `leftLeg`, `rightLeg` | the thigh and calf of that side, and the thigh's roll bone |
| `leftFoot`, `rightFoot` | the foot and toe bones of that side |

`SKEL_ROOT`, the root of the whole skeleton, is no part: a hit the game gives it has `part`
`nil`.

A headshot bonus: a hit to the head takes the rest of the victim's health.

```lua
AddEventHandler('romevi:playerDamaged', function(hit)
    local victim = source
    if hit.part == 'head' and hit.attacker and hit.health > 0 then
        SetPlayerHealth(victim, 0)
    end
end)

AddEventHandler('romevi:playerDied', function(death)
    if death.part == 'head' and death.killer then
        print(('%s: headshot'):format(GetPlayerName(death.killer)))
    end
end)
```

`SetPlayerHealth(victim, 0)` is nobody's kill, so the death it causes has no killer and no
bone; the second handler hears only deaths a hit dealt. The same two fields are on shared
peds' damage and deaths: see [Peds and objects](peds-and-objects.md).

The bone is read in the shooter's game, where the hit happens; like the rest of the fight it is
**not tried in the game yet**.

## Health the server keeps

The server keeps each player's health. It takes a game's own report only downward, and lets it
rise by at most 5 points a second, so a game cannot heal itself at once. A spawn puts the
player back to full health.

There is no server function yet that sets a player's health directly. A native heal
(`SET_ENTITY_HEALTH` in the player's game) shows at once in that game, and the server's count
catches up at that rate.

## Game hooks: who can hurt whom

A game reports its player's hits (and the explosions, launches and fires that start in it)
only with its **engine hooks** on. The launcher turns them on; while they are tried in the
game they are off by default. Each game tells the server whether its hooks are on.

- **Hooks on:** the game reports what its player hit. A stand-in cannot be hurt in the game
  that shows it, nor hurt anyone there. The game withholds the explosion and fire damage it
  would do its own player; the server's orders are their harm.
- **Hooks off:** the game reports nothing, so its player hurts no other player. Its player is
  still hurt by the hits others report, and by their own world: falls, drowning, and fire,
  which the game burns them with itself.

The hooks and the server's hit judgement are built, and **not tried in the game yet**.

## A complete example

`resources/[examples]/arena` in the server package is a team deathmatch on these rules: two
teams, a safe zone at each spawn, friendly fire off, a stronger revolver, and respawns five
seconds after a death.
