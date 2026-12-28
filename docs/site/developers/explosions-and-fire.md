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

The server checks what a game reports before it counts, and the server's owner says what one that
does not pass gets ([`blast_claim_check`](ref:setting/blast_claim_check)). A refused report is
shown only in the game that made it, and hurts nobody.

`reporter` in the hooks below is always the player whose game reported it, also when `owner` is nil.

## Explosion types

An explosion type is the game's number for it. The game has 68, 0 to 67, and the
[explosions](/catalog/explosions) of the game catalog list them with their names, radius and
damage: 0 is a grenade, 1 a sticky bomb, 2 a molotov, 5 a car, 7 a petrol pump, 14 BZ gas, 38 a
rocket.

Scripts written for an earlier server may use other numbers: see
[Explosion types](migrating.md#explosion-types-are-the-games-numbers).

## Damage, from distance

Each explosion type hurts by the game's own data for it: its damage at the centre, falling to its
damage at the edge of its radius, and nothing past that. Points are of a 100-point health bar,
scaled to the victim's maximum, and no type takes more than a whole bar by itself. Some of them:

| Type | At the centre | A whole bar within | At the edge | Nothing past |
| --- | --- | --- | --- | --- |
| Grenade (0) | 100 | | 37.5 | 6 m |
| Molotov (2) | 15, and it leaves a fire | | 2 | 2 m |
| Car (5) | 100, and it leaves a fire | 5.2 m | 30 | 7 m |
| Petrol pump (7) | 100, and it leaves a fire | 6.9 m | 37.5 | 8.5 m |
| BZ gas (14) | 5 | | 0 | 3 m |
| Rocket (38) | 100 | 4.7 m | 25 | 7 m |
| A number the game has no type for | 50 | | 0 | 8 m |

A type that hurts for as long as it lasts in the game (gas, steam, a jet of flame) takes 5 to 20
points once. A type whose damage you set does all of it within a quarter of its radius, and falls
to nothing at the radius.

- Distances are judged where each player was when the reporting game saw it. **Walls count
  where there are boxes**: a player an occluder box shields from the centre is not hurt (see
  [Visibility](visibility.md)). Without boxes, or with the owner's `hit_cover off`, a player
  behind cover is still hurt. On doubt the explosion hits.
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
| [`World.SetExplosionDamage(type, damage?, radius?)`](ref:function/World.SetExplosionDamage) | A type's damage at its centre, 0 to 1000 points, and the radius where it falls to nothing, 0.5 to 100 m; the type's own radius when left out. nil damage goes back to the table. |
| [`World.SetProjectileAllowed(weapon, allowed)`](ref:function/World.SetProjectileAllowed) | Whether a launcher or thrown weapon's rockets or grenades may be launched: its `WEAPONSPEC_` name, its hash, or `'all'`. |
| [`World.SetFireAllowed(allowed)`](ref:function/World.SetFireAllowed) | Whether players' games may start fires, and their word that their player burns. |
| [`World.AddNoBlastZone(name, position, radius)`](ref:function/World.AddNoBlastZone) | A circle on the ground around the position, at any height, where no explosion, launch or fire is taken. A name of 1 to 64 bytes; a radius up to 10000 m. The same name again moves it. |
| [`World.RemoveNoBlastZone(name)`](ref:function/World.RemoveNoBlastZone) | Removes a zone this resource added; `false` when it had none of that name. |

```lua
local grenade = 0
local bzGas = 14

World.AddNoBlastZone('spawn', Vector3(-990.0, -2700.0, 20.0), 20.0)
World.SetExplosionDamage(grenade, 60, 6.0)
World.SetExplosionAllowed(bzGas, false)
```

The rules a resource set go when it stops.

## Explosions and fires of your own

| Function | What it does |
| --- | --- |
| [`World.CreateExplosion(position, type, options?)`](ref:function/World.CreateExplosion) | An explosion of one of the game's types, shown in every game in range. [`options`](ref:shape/ExplosionOptions) is `{ scale, owner }`: a scale of 0 to 4 (1 when left out), and the player blamed for its damage. |
| [`World.StartFire(position, owner?, options?)`](ref:function/World.StartFire) | A fire on the ground; `owner` is the player blamed. With [`options`](ref:shape/FireOptions) `{ duration }` (1 to 600 seconds) it lasts that long, and the second value it returns is its id. |
| [`World.StopFire(id)`](ref:function/World.StopFire) | Puts out one of your resource's lasting fires: `false` when it has none of that id. |
| [`World.StopFiresNear(position, radius, options?)`](ref:function/World.StopFiresNear) | Puts out whatever burns within `radius` (0.5 to 100 m) in the games near, and ends every resource's lasting fires there: how many ended. `options.bucket` names the routing bucket (0 when left out). |
| [`World.GetFires()`](ref:function/World.GetFires) | Your resource's lasting fires: [`{ id, position, owner, secondsLeft }`](ref:shape/LastingFire), by id. |
| [`player:SetOnFire(owner?)`](ref:method/Player:SetOnFire) | Sets a player alight. `true`, or `false` and [`'not-spawned'`](ref:reason/not-spawned), [`'dead'`](ref:reason/dead) or [`'gone'`](ref:reason/gone). |

Their damage is computed as any other's. An explosion or a fire of a resource goes off in the
[routing bucket](routing-buckets.md) of its owner, and in bucket 0 when it has none.

### Fires that last

A fire is lit on the ground under the place you give, up to 5 m below it, so a player's own
position will do. A fire without a duration is shown once to the games within 250 m, and the server keeps it for
its damage for 20 seconds; a player who comes near later does not see it. A fire with a duration
is the server's for that long:

- every game within 250 m is shown it, and a player who comes near later is shown it on arrival;
- a game near it is told to light it again every 5 seconds, which lights it only where the game
  let it burn out, so it keeps burning however long the game's own fire lasts. Its flames die down
  about every 20 seconds and are up again a few seconds later;
- whoever comes into it is set alight, by the same rules as any other fire, for as long as it
  lasts, and its owner is blamed;
- when its time is up, when [`World.StopFire`](ref:function/World.StopFire) or
  [`World.StopFiresNear`](ref:function/World.StopFiresNear) ends it, or when your resource stops,
  it is put out in every game near it, 10 m round its place, or half the way to the nearest other
  fire that goes on.

Fires less than 3 m apart are shown as one. Nothing a player's game does puts a lasting fire out: one it
puts out for itself (with an extinguisher, say) is lit again. To let players put fires out, call
[`World.StopFiresNear`](ref:function/World.StopFiresNear). Everything burning there ends then, fires
players lit too.

The server keeps at most 32 lasting fires, and one resource 16; `World.StartFire` raises past
either.

```lua
local campfire

Command.Register('campfire', function(player)
    if not player then return end
    local _, id = World.StartFire(player:GetPosition(), player, { duration = 600 })
    campfire = id
end)

Command.Register('douse', function(player)
    if campfire then World.StopFire(campfire) end
    campfire = nil
end)
```

```lua
local rocket = 38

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

## The map's objects

A blast that breaks a display case or another object of the map breaks it in every game near it:
the game that saw it break reports it. See [Broken and looted map objects](map-objects.md).

## Routing buckets

An explosion, a launch or a fire reaches only the [routing bucket](routing-buckets.md) it happens
in: a game's in its player's bucket, a resource's in its owner's.

## A complete example

The `arena` example resource that comes with the server keeps its spawns free of blasts, weakens
grenades, forbids BZ gas, and drops a rocket in the middle every two minutes.
