---
title: The console
description: The server's console, its keys, and every built-in command.
audience: owners
order: 5
section: Running a server
---

# The console

The server's window is its console. The log prints above a `romevi ›` prompt, one line each:
the time, the topic, and what happened. You type commands at the prompt.

```text
12:04:31  resource  chat started
12:04:31  resource  error: shops did not start: server.lua line 42: attempt to index a nil value (local 'item')
12:05:02  script    chat · Kai said hello
romevi › status
```

A line is the time, the topic, then the message. Errors start with `error:`, warnings with
`warning:`. A resource's own [`print`](ref:global/print) shows under the `script` topic as
`<resource> · <text>`.

## Keys

- **Tab** opens completions with a description of each: commands first, then whatever the
  command takes next (players by id and name, resources, categories, settings, levels,
  topics, a resource command's `--options`). Tab again moves through them.
- The **grey hint** after the cursor shows what a command takes. **→** accepts the rest of a
  command's name.
- **↑** and **Ctrl+R** go back through earlier commands. They are kept in
  `db/console_history.txt`.
- A known command shows green as you type it, an unknown one red.
- **Ctrl+C** twice, **Ctrl+D** or `quit` stops the server cleanly.

## Commands

| Command | What it does |
| --- | --- |
| `help [command]` | Every command, or one command's arguments and options |
| `status` | Name, UDP address, how it is reached, server key, open connections, players, resources, voice, uptime, what synchronisation costs, and the routing buckets open besides 0 |
| `players` | Who is on: their ids, names, admins, reconnecting players, routing buckets other than 0 and portal account ids |
| `kick <player> [reason]`, `ban <player> [reason]`, `unban <account>` | [Moderation](moderation.md) |
| `admins`, `admin add\|remove <account>` | List admins, or add and remove one until the server restarts |
| [`money <player> [cash\|bank set\|add\|remove <amount>]`](ref:command/money) | A player's cash and bank, or change one (see below) |
| `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | [Permissions](permissions.md), until the server stops |
| `list_aces`, `list_principals`, `test_ace <principal> <object>` | What the permissions are, and whether one is allowed |
| `sv_hostname [name]`, `sv_maxclients [slots]` | Show or change these settings live, by their server.cfg names (`set voice_radius [metres]` for voice) |
| `set [name] [value]`, `unset <name>` | List, show or set a setting or a variable; put one back to its default |
| `verbosity [level] [topic]` | How much the log shows |
| `exec <file.cfg>` | Run a .cfg file in server.cfg's folder, line by line |
| `invite [hours]` | A new invite code for friends: they type it in the launcher and join even when no port is forwarded (24 hours unless told, 1 to 168). Needs `sv_reach friends` or `everyone` ([Reach](server-cfg.md#reach)) |
| `uninvite` | End every invite code of the server at once |
| `reach` | How players reach the server now: `sv_reach`, the home network's port, UPnP, the address outside |
| `clear`, `quit` | Clear the screen; stop the server |

The console and `server.cfg` share one list of commands, so a command has the same name in
both. Earlier builds had console commands of their own for three settings; they are gone:

| Earlier builds | Now |
| --- | --- |
| `hostname <name>` | `sv_hostname <name>` |
| `maxclients <n>` | `sv_maxclients <n>` |
| `voice_radius <m>` | `set voice_radius <m>` |

`set hostname ...` and `set maxclients ...` now only make variables for resources, and change
nothing about the server: use `sv_hostname` and `sv_maxclients`.

## Resource commands

Each takes a resource's name or a `[category]`. See [Resources](resources.md).

| Command | What it does |
| --- | --- |
| [`ensure <resource>`](ref:command/ensure) | Start a resource (or a `[category]`), or restart it when it runs |
| [`start <resource>`](ref:command/start) | Start a resource, or every resource in a `[category]`, from its files; refused if it already runs |
| [`stop <resource>`](ref:command/stop) | Stop a resource, or every resource in a `[category]` |
| [`restart <resource>`](ref:command/restart) | Stop a resource (or a `[category]`) and start it again from its files |
| [`refresh`](ref:command/refresh) | Restart every resource from its files |
| [`resources`](ref:command/resources) (`res`) | Every resource, running or not, and why one failed |

Resources add their own commands with [`Command.Register`](ref:function/Command.Register).
They show in `help` with the arguments and `--options` their resource describes, and
complete with Tab like the built-in ones. A resource's own `set` variables are read by its
scripts with [`Server.GetSetting`](ref:function/Server.GetSetting).

## How much the log shows

The levels are `error`, `warn`, `info` (the default), `debug` and `trace`. At `debug` and
`trace` the log also shows hooks, commands and every event resources handle.

```text
romevi › verbosity debug              # everything at debug
romevi › verbosity debug resource     # only the resource topic at debug
romevi › verbosity default resource   # put that topic back
```

The topics are `server`, `portal`, `player`, `admin`, `resource`, `script`, `hook`, `event`,
`command`, `setting` and `money`. `set verbosity debug` in `server.cfg` sets the level at start.

## Money

The server keeps every player's cash and bank balance itself, per portal account, in
`db/world.sqlite`: the same after a restart and on every visit. `money` reads and changes them
for a player who is on the server, by their id (`players` lists the ids):

```text
romevi › money 3
✓ Kai · #3: cash $1,500 · bank $20,000
romevi › money 3 cash add 500
✓ Kai · #3: cash $2,000 (was $1,500)
romevi › money 3 bank remove 50000
✗ Kai · #3 has only $20,000 bank; nothing was taken
```

- `set`, `add` and `remove` change one balance, `cash` or `bank`, by whole dollars.
- A balance holds 0 to 2,147,483,647. A change past that is **refused**, and nothing changes;
  the server never cuts a balance down to fit. Taking more than a player has takes nothing.
- Every change is written at once and shows in the log under the `money` topic, with who made
  it.
- A player may run `/money` too when an ACE allows them `command.money`; admins may, as
  `group.admin` is allowed every command. See [Permissions](permissions.md).

What new players start with, and whether money the game hands out counts, are `server.cfg`
settings: see [server.cfg](server-cfg.md#money).

## Settings on the console

`set` with no arguments lists every setting and variable. `set population_crowd` shows one;
`set population_crowd 0.5` changes it. A value out of range is refused with what the setting
takes, and the old value stays.

The license key, the endpoint, the blocked names and the world weather are read at start only.
The console refuses them (`set license_key ...`, `endpoint_add_udp ...`) with
`<name> is read from server.cfg when the server starts; change it there and restart`: change
them in `server.cfg` and restart. A variable whose name contains `key`, `secret`,
`token`, `password` or `connection_string` is never shown.

## Tools beside the server

The program has a few commands of its own, run from a terminal in the server's folder
**while the server is stopped** (only one process may open the account database):

| Command | What it does |
| --- | --- |
| `romevi-server init [--directory <folder>]` | Writes `server.cfg` and `permissions.cfg` if they are missing |
| `romevi-server server-key` | Prints the server key: what the portal lists and players' games check (see [Install](install.md#the-server-key)) |
| `romevi-server auth-key` | Prints the server's sign-in public key |
| `romevi-server profiles` | Lists the player profiles in the account database, while the server is stopped (on a running server, `players` shows each player's account id) |
| `romevi-server inspect --server <ip:port>` | Lists who is on a running server, without taking a slot. For a server on another PC, add `--server-key <key>` (its `server-key`); it is checked like a game checks it |
