---
title: Particle effects
description: The game's particle effects with the ParticleEffect class, played once at a place or looped at a place or on an entity, for every player near them, those who arrive later included.
audience: developers
order: 22
section: The shared world
---

# Particle effects

The game has particle effects of its own: smoke, sparks, flares, dust, flames. The
[`ParticleEffect`](ref:class/ParticleEffect) class plays them for every player near them, from the
server. A player's game never shares an effect of its own with the others: only the server's
scripts start them, so nobody can fill the world with effects (some of the game's effects start a
real fire).

An effect is named by two words of the game's: its **asset**, the dictionary it is in, and its
**name** in that asset. Either can be given as its hash. The examples on this page use the
placeholders `'your_asset'` and `'your_effect'`: put an effect of the game's in their place.

## Once, at a place

[`ParticleEffect.Play(asset, name, position, options)`](ref:function/ParticleEffect.Play) plays an
effect once in the game of every player within 150 metres of the place, and returns how many games
that was. A player who comes near afterwards sees nothing of it.

```lua
Command.Register('burst', function(player)
    if not player then return end
    ParticleEffect.Play('your_asset', 'your_effect', player:GetPosition(), { scale = 2.0 })
end)
```

## Looped, at a place or on an entity

[`ParticleEffect.Create(asset, name, target, options)`](ref:function/ParticleEffect.Create) starts
a looped effect that runs until you stop it, at a place (a `Vector3`) or on a vehicle, a ped or an
object, which carries it. The server keeps it and gives it to each player's game as the player
comes within 150 metres, so a player who joins or arrives later sees the loops that run. A game
takes it away once its player is 175 metres from it. A loop on an entity moves with the entity,
is seen in the entity's routing bucket, and ends when the entity goes.

```lua
local campfire = ParticleEffect.Create('your_asset', 'your_effect', Vector3(-990.0, -2700.0, 20.0))

Command.Register('flare', function(player)
    if not player then return end
    local car = Vehicle.Create('airbus', Vector3(-985.0, -2700.0, 20.0))
    ParticleEffect.Create('your_asset', 'your_effect', car, { offset = Vector3(0.0, 0.0, 1.0) })
end)
```

[`effect:Stop()`](ref:method/ParticleEffect:Stop) ends a loop in every game and lets what it gave
off fade out; [`effect:Remove()`](ref:method/ParticleEffect:Remove) takes it all away at once. A
resource's loops fade out when it stops. `ParticleEffect.Get(id)` and `ParticleEffect.All()` find
your resource's loops that still run.

## How it is drawn

| Option | What it does |
| --- | --- |
| `rotation` | Turned about x, y and z, in degrees. |
| `offset` | On an entity: where on it, in metres from its middle (up to 50). |
| `scale` | How big: 0.01 to 10, where 1 is the game's own size. |
| `alpha` | How opaque: 0 to 1. |
| `tint` | A colour laid over it, `{ r, g, b }` of 0 to 255. |
| `bucket` | At a place: only players in this routing bucket see it. |

A loop's scale, alpha and tint can be changed while it runs
([`SetScale`](ref:method/ParticleEffect:SetScale), [`SetAlpha`](ref:method/ParticleEffect:SetAlpha),
[`SetTint`](ref:method/ParticleEffect:SetTint)); every game that shows it changes it. A tint shows
on some of the game's effects and not on others.

## Loading and limits

Each game loads an effect's asset before it plays the effect, without holding up the game. The
first time can take a few seconds; a one-shot whose asset has not loaded within ten seconds is not
played in that game. A server runs at most 256 looped effects, and a resource 64; one-shots are
not counted. A name is at most 64 bytes.
