---
title: Server mods
description: Pick mods for your server; every player gets exactly those before they join.
audience: owners
order: 7
section: Configuration
---

# Server mods

You choose the mods of your server, and every player on it has exactly those. ROME VI shows them to a player
before they join, asks once and fetches them. **It is all or nothing**: nobody joins without accepting all of
them, and nobody can take only some. A player's own mods stay where they are and are not used on your server.

Without a `mods.toml` a server has no mods. No resource can add one: only you can.

## Add a mod

In the server's folder, in a terminal:

```text
romevi-server mod add github:someone/benches
```

The server reads where the mod is published, fetches its newest version, looks into the file and enters it in
`mods.toml`. It counts from the server's next start.

| Address | Where it looks |
| --- | --- |
| `github:owner/name`, `gitlab:owner/name`, `codeberg:owner/name` | The project's releases |
| `keystone:...` and `portwatch:id` | The project those lists lead to. ROME VI loads the mod itself: Keystone's own loader is never used |
| `vicemods:owner/name` | Vice Mods: see [below](#vice-mods) |
| The address of a page on one of these sites | The same |
| `own` with `--path my-mods/signs.zip --permission` | Your own file in the server's folder |

| Command | What it does |
| --- | --- |
| `romevi-server mod add <address>` | Adds one. `--id` names it, `--version` takes another version than the newest, `--file` picks one file of a release, `--second` names a second place to fetch it from, `--license` tells its licence and `--permission` says that you may hand it on |
| `romevi-server mod check` | Checks every mod as a start does and looks for newer versions |
| `romevi-server mod update [id] [--version <version>]` | Takes the newest version of one or of all, or the one you name |
| `romevi-server mod remove <id>` | Takes one out |

## Files or a program

ROME VI looks at the bytes of every file, on the server and again on each player's PC. What the page or the
file's name says does not count.

- **Only files**: the game's own formats and nothing that runs. The player's button is **Allow all and join**.
- **A program**: as soon as one file in it can run, or cannot be looked into. The button is then
  **Allow all and join (Risky)**, **Cancel** is chosen first, and every program is named to the player.

**What works today**

| Kind | Works |
| --- | --- |
| Textures (`.ztd`), models of props (`.zdr`) and their archetypes (`.ztyp`) | Yes |
| Cars, weapons, maps, animations, data files, single `.dds` pictures, sounds | Not yet. The server names the part it cannot use and does not start with the mod half working |
| Programs: `.dll` and `.asi` for 64-bit Windows, loaded before the game begins | Yes, for players on Windows. They must work without another loader |
| Scripts, `.exe` files, and mods that need Keystone or another loader to run | No |

At most 64 mods, 8 of them programs. A package has at most 256 MB, 4,096 files and 2 GB unpacked.

## What a program can do

> **A program is a real danger to your players.** It runs with all the rights of the player: it can read,
> change or send their files, passwords and accounts. Nobody can prove that one is harmless, and neither ROME VI nor you can see it from the outside.
> Add a program only when you trust its maker, and prefer mods that are only files.

What ROME VI does about it:

- It runs only after the player said yes to exactly this file. Another version is asked about anew.
- Its hash is checked before each start of the game, and the file cannot be changed while it is used.
- It is loaded only in a game started for your server, never in single player or on another server, and never
  in a game that runs as administrator.
- A list of blocked mods, kept by ROME VI, stops a harmful one on every server. When that list has not been
  readable for a day, servers with programs let nobody join until it is.
- If the game closes right after loading one, the player is told its name and asked before the next try.
- The game's log names every loaded mod with its hash.

**What ROME VI cannot do:** a program is in the same process as the game and ROME VI, and nothing in one
process can be kept safe from another part of it. A harmful one can change the game, ROME VI in memory, and
files of the player's Windows account, ROME VI's among them. Taking the mod out later does not undo that.

Players leave a server with programs by a restart of the game, since a loaded program cannot be taken out.
Settings a program saves beside itself are gone at the next start: each start uses a fresh folder.

## Versions

**A mod never changes its version by itself.** The server looks for newer versions at start and every six
hours, and only tells you.

`mods.toml` is yours. Beside it the server writes `mods.lock.json`: the exact version and hash each mod has, and
the one before. Keep both when you move the server, and leave the second one to the server.

| You want | Do this |
| --- | --- |
| See versions, and what is newer | `mods` on the console |
| The newest version | `mod_update benches`, or `mod_update all` |
| One version | `mod_update benches 1.4.0` |
| The version before | `mod_back benches` |
| A version that no command changes | `version = "1.4.0"` in `mods.toml` |

**The file wins over the command.** With a `version` in `mods.toml` the mod has that one, and the commands
tell you to change it there. Without one, the version of the last command stays.

A change counts at the next restart, or by itself as soon as nobody plays, waits or is joining. To have it at
once, type `mods_apply now`: every player is disconnected and has to join again. `mods_apply` alone reads
`mods.toml` again.

Players then get the new version before they join. Mods that are only files are not asked about again while
source and creator stay the same; a changed or new program always is.

**An update is refused, and the old version stays,** when the file is not what its source says or fails the
check, when it is blocked, when its source or creator changed, when a mod it needs is missing, when it is older
than the version you pinned, or when the games of several players closed right after loading it. The log says which.

## mods.toml

```toml
# mods.toml
[mod.benches]
source = "github:someone/benches"

[mod.our-signs]
source = "own"
path = "my-mods/our-signs.zip"
creator = "Our server"
rights = "own"
```

| Key | What it is |
| --- | --- |
| `source` | Where it comes from, as in the first table. Always needed |
| `version` | The version that counts. Without it: the one in `mods.lock.json` |
| `file` | Which file of a release, when it has several; `{version}` stands for its version |
| `path` | A copy in the server's folder: the file itself of `own` |
| `sha256` | The hash the file must have |
| `name`, `creator`, `license` | What players are shown. What the source itself says wins over your `creator` |
| `rights` | `"own"`: you made it. `"permission"`: its creator allowed you to hand it on |
| `deliver` | `"server"`: your server hands it to players. `"source"`: players fetch it where it is published |
| `second` | Another `https` address, or `"server"`, for when the first one fails |
| `entry` | The `.dll` or `.asi` files of a program that are loaded. Without it: every `.asi`, else its only `.dll` |
| `without` | Mods it asks for that you do without |
| `order` | A number: lower ones come first |

Your server hands a mod out only when its licence allows it or you wrote `rights`. Never add files copied
from the game or from other games. For names and signs of real brands you answer yourself, and a mod is
taken off when its owner complains.

## Vice Mods

The server reads a mod's name, creator, version and hash there without an account. Each player downloads
it with their own account at Vice Mods. ROME VI can switch this off for every server. While it is off,
`mod add vicemods:owner/name` says so and needs one of these:

- `--second <https address>`: the same file somewhere else;
- `--path <file>` and a licence that allows handing it on, or `--permission`: your server hands it out.

Without one of them the mod is not added then. They are worth it at other times too: they save players the
step below, and your server's mods still arrive when Vice Mods cannot be reached.

Players without a token are asked for one before they join:

1. They sign in at Vice Mods and open **Settings**, then **Creator tools**.
2. They create a token with only `projects:read` ticked. Vice Mods may ask them to accept its terms first.
3. They paste it into ROME VI's window.

When it expires, they are asked again. For a mod with mature content, the player has to allow such content
in their account there.

> **The server never gets a player's token.** Never ask players for one, and never give the server an account
> of yours: it needs none.

## When it does not work

| You see | Why |
| --- | --- |
| The server does not start and names a mod | Its file is missing, changed, blocked, or holds a part ROME VI cannot use yet. `romevi-server mod check` says it again without starting |
| A player reads "The game has to be started again for this server's mods" | Another set of programs is in their game. Joining from the launcher starts it anew |
| A player reads that their game did not get the mods ready in time | For five minutes it got no further with the mods' files, and it left so that everyone has the same. They join again |
| A player reads that a mod could not be loaded | The reason follows: a missing library, a game run as administrator, or a close right after loading it the last time |
| A resource needs one of your mods | It names it with [`needs_mods`](ref:manifest/needs_mods) and does not start without it |
