---
title: ROME VI documentation
description: Guides for running a ROME VI server, writing resources for it, and playing on it.
audience: all
order: 0
section: Home
---

# ROME VI documentation

ROME VI (Runtime Online Modding Engine VI) is a multiplayer platform for GTA VI. Players bring
their own copy of the game, install ROME VI's launcher, and join servers that other people
run. Each server has one mode, free roam, and its owner decides what happens there by adding
**resources**: small programs written in Pluto, a superset of Lua.

A resource's scripts run **on the server only**. The server owns the world, and it tells each
player's game what to do. What a resource needs in a player's game it sends there: a page drawn
over the game, or a short in-game function the server runs in that game.

## Pick your guide

| You want to | Start here |
| --- | --- |
| Run a server for your community | [What ROME VI is, for server owners](owners/index.md) |
| Write resources | [Your first resource](developers/first-resource.md) |
| Play on ROME VI servers | [Getting started as a player](players/index.md) |

## The reference

Every class and its members, hook, game native, `server.toml` setting, console command and manifest key has its
own entry in the reference. The guides link to it like this:
[`player:Spawn`](ref:method/Player:Spawn). The guides explain how things fit together; the
reference lists every parameter.

## What is not finished

ROME VI is young, and these guides say so where it matters. Much of the shared world
(vehicles, peds, objects, explosions, the shared streets) is built on the server and in the
game client but **has not been tried in the game yet**. Pages mark those parts with
"Not tried in the game yet". Treat them as designed and built, not as proven.

## Licenses and credits

ROME VI's own code is source-available; the parts that come from free software stay under the
GPL, and the code examples in these docs are under the MIT License, so you can copy them into
your resources. [Licenses](players/licenses.md) has the details. ROME VI is built on the work
of many others: [Credits](players/credits.md) names them.
