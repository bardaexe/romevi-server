---
title: ROME VI in your game runtime
description: Install ROME VI as a mod with one file, which game runtimes it works in, what it downloads, and how to join, update and remove it.
audience: players
order: 3
section: Getting started
---

# ROME VI in your game runtime

If you already play GTA VI on your PC through a game runtime such as VODKA, ROME VI is a mod for
it. You put **one file**, `romevi.dll`, in the runtime's `mods` folder. It downloads the rest of
ROME VI, keeps it up to date and is there the next time you start the game. Your own launcher,
your story and your other mods stay as they are.

**No such runtime?** Then use [ROME VI's launcher](launcher.md): it installs ROME VI's own game build,
which is made for playing on servers. Both ways join the same servers with the same account.

## Which runtimes

| Runtime | Where `romevi.dll` goes | Tried in the game |
| --- | --- | --- |
| **VODKA** 0.7.3 and 0.9.2 | `mods` beside `vodka.exe` | Yes |
| **VIctory Bogdy** 2.7.0 | `mods` beside `victory-amd.exe` or `bogdy.exe` | Not fully |
| **larp-more-better** 0.8.1 | `mods` in its main folder, or beside `larp.exe` | Not fully |
| **LarpCity** 1.3.1 | `mods` in its main folder, or beside `larp.exe` | Not fully |

ROME VI was made for all four from how each of them works, but **only VODKA has really been
played** so far. In the other three something may not work yet:
[tell us what you find](troubleshooting.md#send-a-problem-report). Other versions of these runtimes
may work too. A runtime that loads no mods from a folder, such as the original CNF larp, cannot run
ROME VI.

You also need:

- Windows 10 or 11, 64-bit. This way of playing has not been tried on Linux;
- your own copy of GTA VI, already working in that runtime. ROME VI ships no game files and
  downloads none, and it does not install a runtime for you;
- a ROME VI account, for people 18 or older, made on the portal at [portal.romevi.net](https://portal.romevi.net);
- an internet connection.

## Install

1. Close the game.
2. Download `romevi.dll` from [Downloads](https://portal.romevi.net/downloads) on the portal.
3. Copy it into your runtime's `mods` folder, as in the table above. If there is no `mods` folder
   there, make one. Put it in one place only.
4. Start the game as you always do. A small window in the upper right corner shows the download.
   You can play meanwhile.
5. When it says **ROME VI is installed**, restart the game once.
6. Press **Home**: ROME VI opens over the game. Sign in, and pick a server.

If you lose the connection, the download goes on by itself as soon as it is back. If you close the
game, the next start goes on with it.

**On Vice Mods:** a package for vicemods6.com is coming. It is not there yet; until then, install ROME VI as above.

## What it downloads, and from where

`romevi.dll` is only the first part. It asks ROME VI's own address, `api.romevi.net`, for the
newest version, and downloads it from ROME VI's storage at Cloudflare. You need no
account for that, and it sends nothing about you or your PC. As any site you reach, both see your IP
address.

- **Every version is signed by ROME VI.** The file has our public key in it. A version that is not
  signed with our key, or a file in it that was changed, is not used.
- **Everything goes into one folder**, `%LOCALAPPDATA%\ROME VI\mod`. Only `romevi.dll` itself lies in
  the `mods` folder.
- **Portraits of characters** your game made are kept there too, in `data\portraits`. You can delete
  them ([Portraits of characters](launcher.md#portraits-of-characters)).
- **A program of ours runs beside the game.** It has your account, your friends and the server
  list, and shows an icon near the clock. It ends shortly after the game. If the ROME VI launcher is
  open already, that one does it.

## In single player

ROME VI changes nothing in your story. Only what you open with **Home** is there: your friends,
messages, the server list, settings and support.

## Joining a server, and coming back

1. Press **Home**, choose **Servers** and press **Join**. Before your first server you read
   [what is recorded while you play on servers](privacy.md#gameplay-telemetry), and accept it or not.
2. ROME VI asks before your story ends: **save your story first**, as what is not saved is lost.
   Most joins go straight into the server. Some restart the game, and the question says so: see
   [Joining from single player](joining.md#joining-from-single-player).
3. **Leave the server** in the same place brings you back: the game starts again as you started it,
   with your story and your mods.

Your story's saves are not touched: nothing is written to them while you are on a server.

**Other mods.** On a server ROME VI is the only mod, so that everyone plays the same game. In VODKA
0.9.2 it can restart the game without your other mods and bring them back afterwards. In the other
runtimes, and in VODKA 0.7.3, it tells you which files to move away before you join. It never
changes, moves or deletes another mod's files. VIper is the exception: it is switched off for you in every
runtime, see [With VIper](#with-viper).

## With VIper

VIper (viper-mods.com) is a mod loader that sits in your game runtime. ROME VI is not a VIper mod and does
not come through VIper's store: put `romevi.dll` into the runtime's own `mods` folder, as
[above](#install).

- **VODKA:** `mods` beside `vodka.exe`.
- **LarpCity:** `mods` in its main folder (usually `%LOCALAPPDATA%\larp\mods`), or beside `larp.exe`.
- **Darner, ReVIctory, FoxHound, VIctory and Clancy** cannot run ROME VI. Pick VODKA or LarpCity in
  VIper instead.

Do not put `romevi.dll` into VIper's own folder, `%LOCALAPPDATA%\VIper\mods`: VIper skips it there.

In single player, VIper and its mods run beside ROME VI. On a server ROME VI is the only mod. When you
press **Join**, ROME VI asks whether it may restart the game with VIper switched off. VIper then stays off
while you are on the server, and it is back with its mods when you leave. Nothing of VIper is changed or
removed.

If ROME VI still names VIper when you join, close the game and switch VIper off for your runtime in VIper
Mod Manager, under **Your runtimes**. Then start the game again.

ROME VI and VIper together have **not been tried in the game yet**:
[tell us what you find](troubleshooting.md#send-a-problem-report).

## Updates

Each time the game starts, ROME VI looks for a new version once. It downloads while you play and is used the
next time the game starts. If you close the
game first, ROME VI's icon near the clock stays until the download is done, at most an hour.
`romevi.dll` in your `mods` folder is renewed after the game has closed, when there is a newer one: you never
have to replace it yourself. When a file of ROME VI's is missing or changed, it is downloaded again.

A server and your game need the same version of ROME VI. If a server is older or newer, you read
which of the two is behind: see [When joining fails](joining.md#when-joining-fails).

## What is recorded

In single player ROME VI records nothing of what you do in the game. While you play **on a server**,
the game records what your player does and sends it to ROME VI, to detect and prevent cheating. You accept it before your first server, and
there is no setting that turns it off: without accepting you cannot play on servers. It is kept 90
days. [Privacy and telemetry](privacy.md) says exactly what is recorded.

## Remove it

1. Close the game and wait until ROME VI's icon near the clock is gone.
2. Delete `romevi.dll` from the `mods` folder.
3. Delete the folder `%LOCALAPPDATA%\ROME VI\mod`.

Your game is then as it was before. Your ROME VI account stays:
[Deleting your data](privacy.md#deleting-your-data) says how to delete it.

## When it does not work

**The window says "ROME VI was not installed".** The game runs without ROME VI. The line below says why:

| It says | What to do |
| --- | --- |
| No connection to romevi.net | It tries again by itself for as long as the game runs. If it stays, check your internet connection, and that a firewall does not block the game, then start the game again |
| The connection was lost | Start the game again: the download goes on where it stopped |
| The disk is full | Free some space on the drive Windows is on. ROME VI asks for about four times the size of the download |
| The download was not right | Something on the way changed the download, so nothing of it was used. Start the game again |
| romevi.net has a problem | Wait a little, then start the game again |
| Its files could not be written | An antivirus program may hold them. Start the game again |
| There is no version to download yet | Nothing is published yet |

**Nothing shows at all, and Home does nothing.** The runtime did not load the file: look at the folder's
place and name again, and that mods are on in the runtime. After the first install, restart the game once.

**"On servers ROME VI is the only mod".** Move the files it names out of the `mods` folder, then start
the game again. Put them back when you play your story.

**Something else.** Press **Home** and open **Support**. What `romevi.dll` did is written in
`%LOCALAPPDATA%\ROME VI\mod\mod.log`: paste that address into the Explorer, and attach the file when
you ask for help.
