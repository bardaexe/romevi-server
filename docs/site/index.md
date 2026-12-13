---
title: ROME VI documentation
description: Guides for running a ROME VI server, writing resources for it, and playing on it.
audience: all
order: 0
section: Home
---

# ROME VI documentation

ROME VI (Rage Online Modding Engine VI) is a multiplayer platform for GTA VI. Players bring
their own copy of the game, install ROME VI's launcher, and join servers that other people
run. Each server has one mode, free roam, and its owner decides what happens there by adding
**resources**: small programs written in Lua.

If you know FiveM, much of this will feel familiar: `server.cfg`, `ensure`, resources in
`[category]` folders, ACE permissions, NUI pages. The big difference is where the scripts run.
On ROME VI a resource runs **on the server only**. There are no client scripts. The server
owns the world, and it tells each player's game what to do.

## Pick your guide

| You want to | Start here |
| --- | --- |
| Run a server for your community | [What ROME VI is, for server owners](owners/index.md) |
| Write resources, or port them from FiveM | [Your first resource](developers/first-resource.md) |
| Play on ROME VI servers | [Getting started as a player](players/index.md) |

## The reference

Every Lua function, event, game native, `server.cfg` command and manifest key has its own
entry in the reference. The guides link to it like this:
[`SpawnPlayer`](ref:function/SpawnPlayer). The guides explain how things fit together; the
reference lists every parameter.

## What is not finished

ROME VI is young, and these guides say so where it matters. Much of the shared world
(vehicles, peds, objects, explosions, the shared streets) is built on the server and in the
game client but **has not been tried in the game yet**. Pages mark those parts with
"Not tried in the game yet". Treat them as designed and built, not as proven.
