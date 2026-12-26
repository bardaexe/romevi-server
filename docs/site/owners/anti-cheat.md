---
title: Anti-cheat
description: What the anti-cheat does on your server, its flags, what happens at one, and how to see and clear them.
audience: owners
order: 7
section: Configuration
---

# Anti-cheat

What keeps your server fair is **the server's own rules**: it decides damage, health, seats, pickups
and money itself and refuses what a game may not say, so much of what a cheat wants is simply not
possible.

> **ROME VI's anti-cheat program is not part of this version.** Nothing looks for players who cheat,
> on the server or on a player's PC, and the log says so at start: `This server runs without
> anti-cheat detection: only the server's own rules apply.` The flags, the settings and the commands
> below work for what your own resources report.

## Flags

When the server is given a reason to doubt a player, it holds a **flag** against their account, in
one category: `movement`, `combat`, `entity`, `economy`, `protocol`, `integrity`, `environment`,
or `resource` for what your own resources reported. A flag has a state:

| State | What it means for you |
| --- | --- |
| `watch` | Worth a second look, no more. Nothing happens by itself |
| `suspect` | A strong reason. Nothing happens by itself unless you set it |
| `confirmed` | Certain. The player is banned from your server, unless you set something softer |

`watch` and `suspect` fade as the player goes on playing without a new reason; `confirmed` stays
until you clear it. A flag stays with the account when the player leaves and comes back.

You see a flag's category and state, never what led to it, and neither does the player: a
player the server removes is told only that they were. Please keep it so when you talk to them. A
cheat's author learns most from being told what gave them away.

## Recording first

By default the server only **records** (`anticheat_mode record`): what your resources report is
kept, and raises no flag, tells no resource and removes nobody. Switch to `live` when you want
flags to count:

```toml
[anticheat]
mode = "live"
```

## Settings

| Command | What it does | Default |
| --- | --- | --- |
| [`anticheat.mode = "record"\|"live"`](ref:setting/anticheat_mode) | Only record, or raise flags | record |
| [`anticheat.categories.<category> = "record"\|"live"`](ref:setting/anticheat_category_movement) | The same for one category, while the mode is `live`: `movement`, `combat`, `entity`, `economy`, `protocol`, `integrity`, `environment`, `resource` | live |
| [`anticheat.on_suspect = "none"\|"kick"`](ref:setting/anticheat_on_suspect) | What the server does when a flag becomes `suspect` | none |
| [`anticheat.on_confirmed = "ban"\|"kick"\|"none"`](ref:setting/anticheat_on_confirmed) | What it does at `confirmed` | ban |
| [`anticheat.ban_days = n`](ref:setting/anticheat_ban_days) | How long that ban lasts, 1 to 3650 days; 0 for ever | 0 |
| [`anticheat.trust_strong = ["names"]`](ref:setting/anticheat_trust_strong) | Resources whose reports may make a player `suspect` | none |
| [`anticheat.trust_proof = ["names"]`](ref:setting/anticheat_trust_proof) | Resources whose reports may make a player `confirmed`, which bans them | none |

All of them take effect at once, also on the console. Your resources hear of a flag first
(`AntiCheat.OnFlag`), then the server does what you set.

Trust a resource with `anticheat_trust_proof` only when you know its code: a mistake in it bans
people. The names are separated by spaces.

## On the console

| Command | What it does |
| --- | --- |
| `anticheat` | Whether detection runs, the mode, how many records it was given and how many were lost, the flags, and how many exemptions each resource holds |
| `anticheat flags [player]` | Everyone with a flag, or one player's |
| `anticheat clear <player> [category]` | Clear a player's flags, or one |
| `anticheat exempt <player> <what> [seconds]` | Tell the anti-cheat that a player may do something: `movement`, `flight`, `speed`, `teleport`, `health`, `weapons`, `combat` or `all` |

`<player>` is the id of a player who is here, or `account:<number>` for one who is not, with the
number the log and `anticheat flags` give. To let a banned player back in, clear the flag and lift
the ban:

```
anticheat clear account:12345678901234567890
unban 12345678901234567890
```

## Admins who fly, and other scripted things

What your resources do to a player through the script API is never held against that player: a
teleport, an invincible player, a native the resource runs. A resource that lets a player do
something the server cannot see it did should say so with `AntiCheat.Exempt`; the
[developers' page](../developers/anti-cheat.md) shows how. A resource that exempts everyone all
the time stands out in `anticheat`.

## What is kept

Your server keeps the flags, and for 90 days the records behind them, in `db/world.sqlite`. Nothing of
them is sent to ROME VI.
