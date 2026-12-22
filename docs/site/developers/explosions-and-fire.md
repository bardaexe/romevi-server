---
title: Explosions, projectiles and fire
description: How the server decides blasts, launches and fires, the damage table, and World's rules, functions and hooks.
audience: developers
order: 22
section: The shared world
---

# Explosions, projectiles and fire

The server decides these too. The game where something explodes, where a player launches a rocket
or throws a grenade, or where a fire starts, reports it. The server checks it, applies your rules,
computes the damage to players, and orders every other game in range to show it: explosions within
400 m, projectiles to the games near their path, fires within 250 m. [`World`](ref:class/World)
holds the rules, makes explosions and fires of your own, and tells you what the server took.

A game reports only with its engine hooks on (see
[Fights and damage](fights.md#engine-hooks-who-can-hurt-whom)). None of this has been tried in the
game yet.

## What the server checks

The player is in the world, a detonation is no farther from its launch than the projectile could
fly, and a game reports at most 20 a second. An explosion or a fire is near the player who reports
it, or has a cause the server knows of: the end of their projectile, one of their shots, a shared
vehicle their game simulates, or another blast near there just before. The server's owner says how
near is near, how many a game may report in a minute, and whether one outside that is only logged
(the default) or refused: [`blast_claim_check`](ref:setting/blast_claim_check). A refused report is
shown only in the game that made it, and hurts nobody.

`reporter` in the hooks below is always the player whose game reported it, also when `owner` is nil.

## Explosion types

An explosion type is the game's number for it, 0 to 1023. The server's damage table numbers the
types 0 to 35: 0 grenade, 1 grenade launcher, 2 sticky bomb, 3 molotov, 4 rocket, 5 tank shell,
7 car, 9 petrol pump, 21 tear gas, 23 gas canister, among others. **This build of the game's own
list has not been checked yet**, so these numbers may change.

## Damage, from distance

Each explosion type does full damage within an inner radius, falling to nothing at an outer
radius. Points are of a 100-point health bar, scaled to the victim's maximum:

| Type | Full damage | Within | Nothing past |
| --- | --- | --- | --- |
| Grenade (0) | 100 | 2 m | 8 m |
| Rocket (4) | 100 | 3 m | 10 m |
| Car (7) | 80 | 2.5 m | 9 m |
| Molotov (3) | 15 | 1 m | 4 m |
| Smoke, flare, extinguisher | 0 | | |
| A type the table does not know | 50 | 2 m | 8 m |

- Distances are judged where each player was when the reporting game saw it. **Walls do not
  count**: a player behind cover near a blast is still hurt.
- A fire lasts 20 s. A player who comes within 3.5 m catches fire and burns for 6 s, 12 points a
  second.
- The player whose grenade, rocket or fire it was is blamed. Nobody is blamed for a car or a gas
  pump going off by itself.
- With friendly fire off, teammates spare each other, but a player's own grenade still hurts them.
- The damage is put to [`Player.OnDamaged`](ref:hook/Player.OnDamaged) with `cause`
  `'explosion'` or `'fire'`, before it is dealt: a handler may refuse it. It names no bone:
  `bone` is `0` and `part` is nil.

## Your rules

| Function | What it does |
| --- | --- |
| [`World.SetExplosionAllowed(type, allowed)`](ref:function/World.SetExplosionAllowed) | Whether players' games may cause an explosion type; `'all'` for every type (each type's own setting is forgotten). |
| [`World.SetExplosionDamage(type, damage?, radius?)`](ref:function/World.SetExplosionDamage) | A type's damage at its centre, 0 to 1000 points, and the radius where it falls to nothing, 0.5 to 100 m. nil damage goes back to the table. |
| [`World.SetProjectileAllowed(weapon, allowed)`](ref:function/World.SetProjectileAllowed) | Whether a launcher or thrown weapon's rockets or grenades may be launched: its `WEAPONSPEC_` name, its hash, or `'all'`. |
| [`World.SetFireAllowed(allowed)`](ref:function/World.SetFireAllowed) | Whether players' games may start fires, and their word that their player burns. |
| [`World.AddNoBlastZone(name, position, radius)`](ref:function/World.AddNoBlastZone) | A circle on the ground around the position, at any height, where no explosion, launch or fire is taken. A name of 1 to 64 bytes; a radius up to 10000 m. The same name again moves it. |
| [`World.RemoveNoBlastZone(name)`](ref:function/World.RemoveNoBlastZone) | Removes a zone this resource added; `false` when it had none of that name. |

```lua
local grenade = 0
local tearGas = 21

World.AddNoBlastZone('spawn', Vector3(-990.0, -2700.0, 20.0), 20.0)
World.SetExplosionDamage(grenade, 60, 6.0)
World.SetExplosionAllowed(tearGas, false)
```

The rules a resource set go when it stops.

## Explosions and fires of your own

| Function | What it does |
| --- | --- |
| [`World.CreateExplosion(position, type, options?)`](ref:function/World.CreateExplosion) | An explosion of one of the game's types, shown in every game in range. [`options`](ref:shape/ExplosionOptions) is `{ scale, owner }`: a scale of 0 to 4 (1 when left out), and the player blamed for its damage. |
| [`World.StartFire(position, owner?)`](ref:function/World.StartFire) | A fire on the ground; `owner` is the player blamed. |
| [`player:SetOnFire(owner?)`](ref:method/Player:SetOnFire) | Sets a player alight. `true`, or `false` and [`'not-spawned'`](ref:reason/not-spawned), [`'dead'`](ref:reason/dead) or [`'gone'`](ref:reason/gone). |

Their damage is computed as any other's. An explosion or a fire of a resource goes off in the
[routing bucket](routing-buckets.md) of its owner, and in bucket 0 when it has none.

```lua
local rocket = 4

Timer.Every(120000, function()
    World.CreateExplosion(Vector3(-990.0, -2700.0, 20.0), rocket, { scale = 1.5 })
end)
```

```lua
Command.Register('ignite', function(admin, args)
    local ok, reason = args[1]:SetOnFire(admin)
    print('Set alight:', ok, reason)
end, { restricted = true, params = { { name = 'target', type = 'player' } } })
```

## What you hear

| Hook | Handler | When |
| --- | --- | --- |
| [`World.OnExplosion`](ref:hook/World.OnExplosion) | `fn(explosion)` | The server took an explosion: a game reported it, or a resource made one. |
| [`World.OnProjectile`](ref:hook/World.OnProjectile) | `fn(player, projectile)` | A player launched a rocket or threw a grenade, and the server took it. |
| [`World.OnFire`](ref:hook/World.OnFire) | `fn(fire)` | The server took a fire: on the ground, on a player, or on a shared vehicle. |

A [`WorldExplosion`](ref:shape/WorldExplosion) has `type`, `position`, `scale`, `owner` (the player
blamed), `weapon` (0 for none), `projectile` (true when a rocket or a grenade detonated), `vehicle`
(the shared vehicle that exploded, if it was one) and `reporter` (the player whose game reported
it; nil when a resource made it).

A [`WorldProjectile`](ref:shape/WorldProjectile) has `id` (the server's number for this launch),
`weapon`, `position` (where it left) and `velocity` (in metres per second).

A [`WorldFire`](ref:shape/WorldFire) has `position`, `owner`, `player` (the player set alight; nil
for a fire on the ground), `vehicle` (the shared vehicle set alight, if one was), `weapon` and
`reporter`.

```lua
World.OnExplosion(function(explosion)
    if explosion.reporter then
        print(explosion.reporter.Name, 'reported type', explosion.type, 'at', explosion.position)
    end
end)
```

```lua
World.OnProjectile(function(player, projectile)
    print(player.Name, 'launched', projectile.id, 'at', projectile.velocity:Length(), 'm/s')
end)
```

```lua
World.OnFire(function(fire)
    if fire.player then
        print(fire.player.Name, 'is on fire')
    end
end)
```

## Shared vehicles

Only the game that simulates a shared vehicle may report its explosion or fire. Its explosion makes
it a wreck: `World.OnExplosion` hears it with `vehicle` set, and
[`Vehicle.OnDestroyed`](ref:hook/Vehicle.OnDestroyed) follows. See [Vehicles](vehicles.md).

## Routing buckets

An explosion, a launch or a fire reaches only the [routing bucket](routing-buckets.md) it happens
in: a game's in its player's bucket, a resource's in its owner's.

## A complete example

The `arena` example resource that comes with the server keeps its spawns free of blasts, weakens
grenades, forbids tear gas, and drops a rocket in the middle every two minutes.
