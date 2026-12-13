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
`warning:`. A resource's own `print` shows under the `script` topic as `<resource> · <text>`.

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
| `status` | Name, address, players, resources, voice, uptime, what synchronisation costs, and the routing buckets open besides 0 |
| `players` | Who is on: their ids, names, admins, reconnecting players, routing buckets other than 0 and portal account ids |
| `kick <player> [reason]`, `ban <player> [reason]`, `unban <account>` | [Moderation](moderation.md) |
| `admins`, `admin add\|remove <account>` | List admins, or add and remove one until the server restarts |
| `add_ace`, `remove_ace`, `add_principal`, `remove_principal` | [Permissions](permissions.md), until the server stops |
| `list_aces`, `list_principals`, `test_ace <principal> <object>` | What the permissions are, and whether one is allowed |
| `resources` | Every resource: running, stopped, or why it failed |
| `start`, `stop`, `restart`, `ensure <resource or [category]>`, `refresh` | [Resources](resources.md) |
| `hostname [name]`, `maxclients [slots]`, `voice_radius [metres]` | Show or change these settings live |
| `set [name] [value]`, `unset <name>` | List, show or set a setting or a variable; put one back to its default |
| `verbosity [level] [topic]` | How much the log shows |
| `exec <file.cfg>` | Run a .cfg file in server.cfg's folder, line by line |
| `clear`, `quit` | Clear the screen; stop the server |

Resources add their own commands. They show in `help` and complete with Tab like the
built-in ones.

## How much the log shows

The levels are `error`, `warn`, `info` (the default), `debug` and `trace`. At `debug` and
`trace` the log also shows hooks, commands and every event resources handle.

```text
romevi › verbosity debug              # everything at debug
romevi › verbosity debug resource     # only the resource topic at debug
romevi › verbosity default resource   # put that topic back
```

The topics are `server`, `portal`, `player`, `admin`, `resource`, `script`, `hook`, `event`,
`command` and `setting`. `set verbosity debug` in `server.cfg` sets the level at start.

## Settings on the console

`set` with no arguments lists every setting and variable. `set population_crowd` shows one;
`set population_crowd 0.5` changes it. A value out of range is refused with what the setting
takes, and the old value stays.

The license key, the endpoints, the directory and the world weather are read at start only:
change them in `server.cfg` and restart. A variable whose name contains `key`, `secret`,
`token`, `password` or `connection_string` is never shown.

## Tools beside the server

The program has a few commands of its own, run from a terminal in the server's folder
**while the server is stopped** (only one process may open the account database):

| Command | What it does |
| --- | --- |
| `romevi-server init [--directory <folder>]` | Writes `server.cfg` and `permissions.cfg` if they are missing |
| `romevi-server auth-key` | Prints the server's sign-in public key |
| `romevi-server profiles` | Lists the player profiles in the account database, while the server is stopped (on a running server, `players` shows each player's account id) |
| `romevi-server inspect --server <ip:port>` | Lists who is on a running server, without taking a slot |
