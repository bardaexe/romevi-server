---
title: ROME VI with another launcher
description: How to add ROME VI to a game another launcher starts, with one file in its mods folder, how it installs and updates itself, and what to do when it does not.
audience: players
order: 3
section: Getting started
---

# ROME VI with another launcher

You don't need the ROME VI launcher to play. ROME VI is also a mod: one file, `romevi.dll`, in the mods
folder of the game runtime you use. It downloads everything else by itself.

## Install it

1. Download **romevi.dll** from [the portal's Downloads page](https://portal.romevi.net/downloads).
2. Put it into your runtime's `mods` folder. Make the folder if there is none.

   | Runtime | Its `mods` folder |
   | --- | --- |
   | VODKA | Beside `vodka.exe` |
   | VIctory Bogdy | Beside `victory-amd.exe` or `bogdy.exe` |
   | larp-more-better | In its main folder, or beside `larp.exe` |
   | LarpCity | Beside `larp.exe` |

3. Start the game as always. A small window in the upper right corner says that ROME VI is being
   downloaded. You can play meanwhile.
4. When it says **ROME VI is installed**, restart the game once. Then press **Home**.

Closing the game early is fine: the next start goes on with the download.

## Updates and repair

ROME VI keeps itself up to date. A new version is downloaded while you play and used the next time the
game starts. It never goes back to an older version. When a file of ROME VI's is missing or changed, it is
downloaded again.

You never have to replace `romevi.dll` yourself.

## When it is not installed

The window says why. The game runs without ROME VI either way.

| It says | What to do |
| --- | --- |
| No connection to romevi.net | It tries again a few times by itself. If it stays, check your internet connection, and that a firewall does not block the game, then start the game again |
| The connection was lost | Start the game again: the download goes on where it stopped |
| The disk is full | Free some space on the drive Windows is on. ROME VI asks for about four times the size of the download |
| The download was not right | Something on the way changed the download, so nothing of it was used. Start the game again |
| romevi.net has a problem | Wait a little, then start the game again |
| Its files could not be written | An antivirus program may hold them. Start the game again |
| There is no version to download yet | Nothing is published yet |

Nothing shows at all? Then the runtime did not load the file: look at the folder's place and name again,
and that mods are on in the runtime.

What ROME VI did is written in `%LOCALAPPDATA%\ROME VI\mod\mod.log`: paste that address into the
Explorer, and attach the file when you ask for help.

## Is it safe?

`romevi.dll` downloads only from ROME VI. Every version is signed, and each file is checked before it is
used: a file that is not ROME VI's is never started. It needs no account to download it, and it
changes no file of the game, of your runtime or of another mod.

## Remove it

Delete `romevi.dll` from the mods folder, then the folder `%LOCALAPPDATA%\ROME VI\mod`.
