---
title: Explosions, projectiles and fire
description: How the server judges blasts, launches and fires, the damage table, and the rules a resource sets.
audience: developers
order: 14
section: The shared world
---

# Explosions, projectiles and fire

The server decides these too. The game where something explodes, where a player launches a
rocket or throws a grenade, or where a fire starts, reports it. The server checks it, applies
your rules, and orders every other game in range to show it: explosions within 400 m,
projectiles to the games near their path, fires within 250 m.

A game reports only with its engine hooks on (see [Fights](fights.md#game-hooks-who-can-hurt-whom)).
None of this has been tried in the game yet.

## What the server checks

The player is in the world, the place is near them, a detonation is no farther from its launch
than the projectile could fly, and a game reports at most 20 a second. A refused report is shown
only in the game that made it, and hurts nobody.

## Damage, from distance

Each explosion type does full damage within an inner radius, falling to nothing at an outer
radius. Points are of a 100-point health bar, scaled to the victim's maximum:

| Type | Full damage | Within | Nothing past |
| --- | --- | --- | --- |
| Grenade | 100 | 2 m | 8 m |
| Rocket | 100 | 3 m | 10 m |
| Car | 80 | 2.5 m | 9 m |
| Molotov | 15 | 1 m | 4 m |
| Smoke, flare, extinguisher | 0 | | |
| Any other | 50 | 2 m | 8 m |

- Distances are judged where each player was when the reporting game saw it. **Walls do not
  count**: a player behind cover near a blast is still hurt.
- A fire lasts 20 s. A player who comes within 3.5 m catches fire and burns for 6 s, 12 points a
  second.
- The player whose grenade, rocket or fire it was is blamed. Nobody is blamed for a car or a gas
  pump going off by itself.
- Safe zones protect the players in them. With friendly fire off, teammates spare each other,
  but a player's own grenade still hurts them.
- Damage arrives as [`romevi:playerDamaged`](ref:event/romevi:playerDamaged) with `cause`
  `'explosion'` or `'fire'`. It names no bone: `bone` is `0` and `part` is `nil`.

The types are numbered as GTA V's `explosionType` was (0 grenade, 1 grenade launcher, 2 sticky
bomb, 3 molotov, 4 rocket, 5 tank shell, 7 car, 9 petrol pump, 21 tear gas, 23 gas canister).
**GTA VI's own list has not been checked yet**, so these numbers may change.

## Your rules

| Function | What it does |
| --- | --- |
| [`SetExplosionAllowed(type, allowed)`](ref:function/SetExplosionAllowed) | A type allowed or not; `'all'` for every type |
| [`SetExplosionDamage(type, points, radius)`](ref:function/SetExplosionDamage) | Damage at the centre (0 to 1000) and the outer radius (0.5 to 100 m, `nil` keeps the table's). `nil` points goes back to the table |
| [`SetProjectileAllowed(weapon, allowed)`](ref:function/SetProjectileAllowed) | A launcher or thrown weapon (key, `WEAPONSPEC_` name or `'all'`) |
| [`SetFireAllowed(allowed)`](ref:function/SetFireAllowed) | Fires players' games start, and their word that their player burns |
| [`AddNoBlastZone(name, x, y, z, radius)`](ref:function/AddNoBlastZone), [`RemoveNoBlastZone(name)`](ref:function/RemoveNoBlastZone) | A circle on the ground where no explosion, launch or fire is taken |
| [`AddExplosion(x, y, z, type, scale, owner)`](ref:function/AddExplosion) | An explosion of the server's (scale 0 to 4, 1 by default); `owner` is the player blamed |
| [`StartFire(x, y, z, owner)`](ref:function/StartFire) | A fire on the ground |
| [`SetPlayerOnFire(player, owner)`](ref:function/SetPlayerOnFire) | Sets a player alight |

```lua
-- Keep the spawn clean, weaken grenades, no tear gas, and a rocket in the middle now and then.
AddNoBlastZone('spawn', -1020.0, -2730.0, 20.0, 20.0)
SetExplosionDamage(0, 60, 6.0)        -- grenade
SetExplosionAllowed(21, false)        -- tear gas

CreateThread(function()
    while true do
        Wait(120000)
        AddExplosion(-990.0, -2700.0, 20.0, 4)   -- rocket, nobody's
    end
end)
```

## Events

`source` is the player whose game reported it, `0` for the server's own.

| Event | Data |
| --- | --- |
| [`romevi:explosion`](ref:event/romevi:explosion) | `{type, x, y, z, scale, owner, weapon, projectile, vehicle}`; `projectile` is true for a launch's detonation |
| [`romevi:projectile`](ref:event/romevi:projectile) | `{id, weapon, x, y, z, vx, vy, vz}`: the launch, its place and velocity |
| [`romevi:fire`](ref:event/romevi:fire) | `{x, y, z, owner, player, vehicle, weapon}`; `player` is the player set alight, `nil` for a fire on the ground |

## Shared vehicles

Only the game that simulates a shared vehicle may report its explosion or fire. Its explosion
makes it a wreck, and resources hear [`romevi:vehicleDestroyed`](ref:event/romevi:vehicleDestroyed).

## A complete example

The `arena` example keeps its spawns free of blasts, weakens grenades, forbids tear gas, and
drops a rocket in the middle every two minutes.
