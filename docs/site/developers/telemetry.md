---
title: Telemetry
description: What players' games record and send to ROME VI, how your resources show up in it, and why a server cannot read it, change it or turn it off.
audience: developers
order: 31
section: Going further
---

# Telemetry

Each player's game records what the player does and sends it to ROME VI, where it is kept for
90 days for future anti-cheat work: knowing what real play looks like before writing rules
about it. This page says what that means for a resource developer.

## What is recorded

- The player's position and heading, 10 times a second.
- What they do: shooting, aiming, melee, reloading, getting in and out of vehicles, switching
  weapons, jumping, climbing, cover, falling, launching and throwing, pickups, doors, dealing
  with street entities.
- Every shot, as a ray, and every hit, damage and death.
- **The server's decisions, as the game received them**: damage applied, deaths, respawns,
  refused hits, seats given or refused, positions set, health set, weapons given or removed,
  explosions and fires shown or refused, vehicles brought in, simulation handed over, pickups,
  door locks, ped tasks, street cells and entities.

So what your resources order a game to do (a [`player:Spawn`](ref:method/Player:Spawn), a
[`player:SetPosition`](ref:method/Player:SetPosition), a [`ped:SetHealth`](ref:method/Ped:SetHealth),
a refused seat) is part of that player's record.

## What is not recorded

- Your scripts, their data, their prints and their console.
- Page contents and callbacks.
- Chat, or anything a player types.
- Natives your resources run, or in-game functions' reports.

## Where it goes

The game sends it **straight to ROME VI**, as the signed-in player, in compressed batches about
once a minute. It never passes through your server: a server could forge what it relays and
frame a player.

This means:

- a server **cannot read** telemetry;
- a server **cannot add to it** or redirect it;
- a resource has **no function** for it.

A server cannot turn it off either. Older versions had a `server.cfg` setting for that; a
line that still has it is skipped with a note in the log.

Players read what is recorded and accept it in the launcher before their first join, and have no
setting to turn it off. Nothing is recorded in two cases that are for testing: the games of players
in the launcher's Developer mode, and a server in
[development mode](../owners/testing-with-bots.md). Nothing tells your server or your resources,
and nothing should depend on it. When the portal cannot take a record, play goes on as always.

## For your own debugging

Telemetry is not a debugging tool: you cannot see it. To watch what happens on your server, use
the server console, your scripts' prints, and the hooks (see [Debugging](debugging.md)).

## For players

Players are told what is recorded in the launcher before their first join, and on the privacy page: [portal.romevi.net/privacy](https://portal.romevi.net/privacy).
Deleting an account deletes its telemetry. See [Privacy and telemetry](../players/privacy.md).
