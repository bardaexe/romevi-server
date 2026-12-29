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

The file `mods.toml`, beside `server.toml`, is the only place where mods are chosen. Without it a server has no
mods. No command and no resource can add one: only you can.

## Add a mod

Write where it is published:

```toml
# mods.toml
[mod.benches]
source = "github:someone/benches"
```

`benches` is a name you choose: small letters, digits, `-` and `_`. Restart the server. It fetches the mod, looks
into the file and starts with it.

| `source` | Where the mod is |
| --- | --- |
| `"github:owner/name"`, `"gitlab:owner/name"`, `"codeberg:owner/name"` | The project's releases |
| `"portwatch:id"` | The project PortWatch's list leads to |
| `"vipermods:id"` | ViperMods: see [below](#vipermods) |
| `"vicemods:owner/name"` | Vice Mods: see [below](#vice-mods) |
| `"https://github.com/owner/name"` | The address of a mod's page on one of these sites does the same |

A file of your own lies in the server's folder and has a `path` instead of a `source`:

```toml
# mods.toml
[mod.our-signs]
path = "my-mods/our-signs.zip"
permission = true
```

`permission = true` says that you made it, or that its creator allowed you to hand it to your players.

| You want | Do this |
| --- | --- |
| Add a mod | Write its `[mod.<name>]` |
| Another version, newer or older | Write `version = "1.4.0"` |
| Take a mod out | Delete its lines |
| Know whether the file is good | `romevi-server check`, in a terminal in the server's folder |

**Every change counts from the next start of the server.** Nothing changes while players are on it.

## Files or a program

ROME VI looks at the bytes of every file on the server. The player's launcher looks again at every program and at every
mod it fetches from the site where it is published; files your server hands out are compared with the server's list. What
the page or the file's name says does not count.

- **Only files**: the game's own formats and nothing that runs. The player's button is **Allow all and join**.
- **A program**: as soon as one file in it can run, or cannot be looked into. The button is then
  **Allow all and join (Risky)**, **Cancel** is chosen first, and every program is named to the player.

**What works today**

| Kind | Works |
| --- | --- |
| Textures (`.ztd`), models of props (`.zdr`) and their archetypes (`.ztyp`) | Yes |
| Cars, weapons, maps, animations, data files, single `.dds` pictures, sounds | Not yet. The server names the part it cannot use and does not start with the mod half working |
| Programs: `.dll` and `.asi` for 64-bit Windows, loaded before the game begins | Yes, for players on Windows. They must work without another loader |
| Scripts, `.exe` files, and mods that need Keystone, VIper, VISE or another loader to run | No |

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

**A mod never changes its version by itself.**

- With a `version`, the mod has exactly that one.
- Without, it takes the newest version at its first start and stays at it until you write one.

At every start the server looks for newer versions, whether you wrote a version or not, and tells you at the
end of its start:

```text
newer versions of mods are out. None is taken by itself: write it in mods.toml, it counts from the next start
  benches 1.4.0 is in use, 1.5.0 is out: write below [mod.benches] version = "1.5.0"
```

A newer version is recommended only when it passed the checks of a start. When it did not, the line says why. A
site that does not answer is named and nothing more happens: the start does not wait for it.

To go back, write the version before. Its file is still on the server, so that works without the internet.

Beside your file the server writes `mods.lock.json`: the exact version and hash of each mod. Leave that one to
the server, and keep both when you move it.

After a change, players get the new version before they join. Mods that are only files are not asked about again
while source and creator stay the same; a changed or new program always is.

## When a mod cannot be used

**The server then does not start**, and says which line of `mods.toml` it is about. It never starts without one
of your mods, or with another version than you wrote. That is so when:

- the version is not on the server and cannot be fetched. A mod that is on the server already needs no
  internet to start;
- its file fails the check, is blocked, or needs a mod you do not have;
- **the file of the same version is not the same file any more**, or the mod has another creator than before.
  Look at the mod's page. Write another version, or, if you trust the new file, give the mod another name, such
  as `[mod.benches-new]`: it then counts as a new mod.

## Every key

| Key | What it is |
| --- | --- |
| `source` | Where the mod is published, as in the first table |
| `version` | Exactly this version |
| `file` | Which file of a release, when it has several; `{version}` stands for its version |
| `path` | A file in the server's folder: your own mod, or, beside `source`, your copy of that mod's file |
| `permission` | `true`: you made it, or its creator allowed you to hand it on |
| `deliver` | `"server"`: your server hands it to players. `"source"`: players fetch it where it is published. Without it: your server, where that is allowed |
| `second` | Another `https` address on GitHub, GitLab, Codeberg or ViperMods, or `"server"`, for when the first way fails |
| `entry` | The `.dll` or `.asi` files of a program that are loaded, such as `["menu.asi"]`. Without it: every `.asi`, else its only `.dll` |
| `without` | Mods it asks for that you do without, such as `["core"]` |

A mod with `source` or `path` alone is complete; the rest is for special cases. Mods are used in the order of the
file. What players read as name, creator and licence comes from the mod itself.

## What you answer for

You choose the mods of your server, and you answer for them and for what they do on your players' PCs.

- **Only mods you may pass on.** Your server hands a mod out only when its licence allows it or you wrote
  `permission = true`. Write that only for a mod you made, or when its creator allowed it.
- **No files copied from the game or from other games.**
- **Names and signs of real brands** are your responsibility. A mod is taken off when its owner complains.
- **No mod that harms players**, spies on them, or takes their accounts or data.
- **ROME VI can block a mod, a creator or a source on every server** at any time, for example when it is harmful or
  breaks someone's rights. Your server then stops using it, and players cannot join with it. A mod that is not blocked
  is not one ROME VI recommends or has examined.

## What your players should know

- The mods are made by other people, not by ROME VI, and you picked them.
- Mods that are programs run on the player's PC with all the player's rights. ROME VI does not check them for safety and
  is not their maker.
- The player decides before each program runs for the first time, and again when it changes. They can take their yes back
  in the launcher; that does not undo what a program already did.

## ViperMods

The `id` is the last part of the mod's address on viper-mods.com: `https://viper-mods.com/mods/some-radio` is
`"vipermods:some-radio"`. Neither you nor your players need an account there.

- **Mods for VIper's own loader cannot be used.** Their page says *VIper Native* at *Framework*. The server says so and
  does not start with one. Of the others, those work that need no other loader.
- **A mod it only links to** comes from the releases of its project on GitHub, GitLab or Codeberg, and players see that
  site as its source.
- **Of most mods it has only the newest file.** When a newer version comes out, players who do not have yours yet can no
  longer fetch it there. The server says so at its start. It concerns only mods your server does not hand out itself.
  Take the newer version, or let your server hand out its file: `path = "my-mods/radio.zip"` and `permission = true`,
  when its creator allowed that.

## Vice Mods

The server reads a mod's name, creator, version and hash there without an account. Each player downloads
it with their own account at Vice Mods. ROME VI can switch this off for every server. While it is off, the
server does not start with such a mod unless it has one of these:

- `second = "https://..."`: the same file somewhere else;
- `path = "my-mods/menu.zip"`, and a licence that allows handing it on or `permission = true`: your server hands
  it out.

They are worth it at other times too: they save players the step below, and your server's mods still arrive
when Vice Mods cannot be reached.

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
| The server says that Keystone is no source any more | Keystone loads mods and does not publish them. The mod now comes from its GitHub project, in the version your server has. Write `github:owner/name` instead of `keystone:owner/name` |
| The server does not start and names a line of `mods.toml` | See [When a mod cannot be used](#when-a-mod-cannot-be-used). `romevi-server check` says again what is wrong with the file, without starting and without the internet |
| A player reads "The game has to be started again for this server's mods" | Another set of programs is in their game. Joining from the launcher starts it anew |
| A player reads that their game did not get the mods ready in time | For five minutes it got no further with the mods' files, and it left so that everyone has the same. They join again |
| A player reads that a mod could not be loaded | The reason follows: a missing library, a game run as administrator, or a close right after loading it the last time |
| A resource needs one of your mods | It names it with [`needs_mods`](ref:manifest/needs_mods) and does not start without it |
