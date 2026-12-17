---
title: Moving to protocol 19
description: What changed for resource authors and for tools that read the reference when ROME VI moved to protocol 19, then to protocol 20, and what stays the same.
audience: developers
order: 26
section: Moving over
---

# Moving to protocol 19

This build of ROME VI speaks protocol 19. It changes how the server and the game talk, three
console commands, and the reference that tools read. **Your Lua and your manifests do not
change.**

## Protocol 20

The build after it speaks protocol 20. Voice travels as datagrams of the game's connection
instead of a stream of its own, and resources gained the [`Voice`](voice.md) group (ranges and
channels). Nothing else changed:

| Where | Before | Now | What you do |
| --- | --- | --- | --- |
| Protocol | 19: voice on a stream of its own | 20: voice on the `VOICE` datagram lane | Nothing in a resource. Players need a game build of protocol 20 |
| Console | [`set voice_radius <m>`](ref:setting/voice_radius): everyone's range | The same, and the range of every player a resource gave none | Nothing |
| Reference | `protocol` 19 | `protocol` 20; schema 3 as before | Nothing |

The rest of this page is the move from protocol 18 to 19.

## What changed

| Where | Before | Now | What you do |
| --- | --- | --- | --- |
| Console | `hostname <name>` | [`sv_hostname <name>`](ref:command/sv_hostname) | Use the new name, in `Command.Run` too |
| Console | `maxclients <n>` | [`sv_maxclients <n>`](ref:command/sv_maxclients) | Use the new name, in `Command.Run` too |
| Console | `voice_radius <m>` | [`set voice_radius <m>`](ref:setting/voice_radius) | Use `set`, in `Command.Run` too |
| Permissions | `command.hostname`, `command.maxclients`, `command.voice_radius` | `command.sv_hostname`, `command.sv_maxclients`, `command.set` | Tell the server's owner which one your resource needs |
| Console | `set hostname ...`, `set maxclients ...` | Plain variables that change nothing | Use `sv_hostname` and `sv_maxclients` |
| Console | `set` of a line read at start only (the license key, the endpoint, the blocked names) | Refused, with a note to change `server.cfg` and restart | Nothing |
| Server program | `romevi-server inspect --name <x>` (the option did nothing) | Refused | Leave the option out |
| Protocol | 18: the server's orders to a game (spawn, teleport, damage, the time and weather...) as named messages | 19: each order in a typed form of its own | Nothing in a resource. Players need a game build of protocol 19 |
| Protocol | A game tolerated an older server | Only a game and a server of the same protocol talk | Nothing |
| Reference | Schema 2, with a list of events | Schema 3: no events | Tools: see [below](#for-tools-that-read-the-reference) |

`server.cfg` and the console share one list of commands now, so a command has the same name in
both. [`server.cfg`](../owners/server-cfg.md) files load as before, and lines that are gone keep
their notes.

## Your Lua and manifests do not change

Classes, groups, methods, hooks and what their handlers get are as they were. So are the
manifest's keys, pages, in-game functions and natives. A resource written for the build before
this one starts on this one as it is.

Scripts never handled the server's orders to a game: they were the framework's own, and
resources heard the server through hooks then as now. A resource's own events
([`Event.On`](ref:function/Event.On), [`Event.Emit`](ref:function/Event.Emit)) did not change
either.

The one thing to look for: a resource that runs one of the three renamed commands.

```lua
-- Before this build: Command.Run('hostname "Leonida Freeroam"')
Command.Run('sv_hostname "Leonida Freeroam"')
Command.Run('sv_maxclients 16')
Command.Run('set voice_radius 30')
```

The same goes for a line a player runs through [`player:RunCommand`](ref:method/Player:RunCommand).
A resource needs the new command's permission to run it, given by the server's owner in
`permissions.cfg`:

```cfg
add_ace resource.my-admin command.sv_hostname allow
add_ace resource.my-admin command.set allow
```

## For tools that read the reference

The reference (`romevi-api.json`, what the docs site, the editor extension and the MCP server
read) changed with the protocol:

- **`schema_version` is 3**, and `protocol` is 19. A tool that checks the schema accepts 3.
  Update the ROME VI extension for VS Code: an older one reads schema 2 only.
- **No events.** The `events` list, `counts.events` and the id kind `event` (`ref:event/...`)
  are gone. Scripts hear the server through hooks only: each class's `hooks`
  ([`Player.OnDamaged`](ref:hook/Player.OnDamaged)), with what a handler gets in `shapes`
  ([`PlayerHit`](ref:shape/PlayerHit)). Point a link to an event at its hook.
- **What only the events said is in the hooks now.** A vehicle proposed
  ([`Vehicle.OnProposed`](ref:hook/Vehicle.OnProposed)), a player entering one
  ([`Vehicle.OnEntering`](ref:hook/Vehicle.OnEntering)), a hit's `bone`
  ([`PlayerHit`](ref:shape/PlayerHit)) and a death's `killer`
  ([`PlayerDeath`](ref:shape/PlayerDeath)). The setting
  [`population_crowd`](ref:setting/population_crowd) no longer links to an event.
- **Commands.** `ref:command/hostname`, `ref:command/maxclients` and `ref:command/voice_radius`
  are gone. [`ref:command/sv_hostname`](ref:command/sv_hostname) and
  [`ref:command/sv_maxclients`](ref:command/sv_maxclients) cover `server.cfg`, the console and
  resources (their `contexts`), and [`ref:setting/voice_radius`](ref:setting/voice_radius) says
  `"console": "set"`.
- **`defined_in`** says where an entry is described in the server's source. Some of those
  places changed in this build: show it as a location, never use it as a key.
