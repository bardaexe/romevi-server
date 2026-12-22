---
title: Developer mode and custom builds
description: Turn on Developer mode, play the Dev channel, start a build as the plain single-player game, and run a ROME VI build of your own from its folder.
audience: players
order: 6
section: Playing
---

# Developer mode and custom builds

Developer mode is for the ROME VI team and for people who build ROME VI themselves. Most
players never need it.

## Turning it on

Open **Settings › Developer** and turn on **Developer mode**. It needs a ROME VI account with the
developer role: without one the launcher says "Needs a ROME VI account with the developer role."

With it on, the launcher shows:

- the **Dev** channel on the PLAY page;
- the **MODS** page in the top bar;
- **Settings › Mods** and **Settings › Network**, and the build tools under **Game and tools**;
- **Run in console** in a build's ⋮ menu, which shows the game's output in a window as it runs;
- **Launch single-player** in a build's ⋮ menu, which starts the plain game with that build
  (see [Single player for testing](#single-player-for-testing));
- **Add your own build** on the PLAY page;
- **Switch servers in place** under **Settings › Developer** (see
  [Switch servers in place](#switch-servers-in-place)).

While Developer mode is on, your game records and sends no
[gameplay telemetry](privacy.md#gameplay-telemetry). When you turn it off, recording on servers
starts again at once, even while you play. The launcher does not ask you to accept the notice
about it while Developer mode is on; it asks before your first join without it.

## Single player for testing

**Launch single-player**, in the selected build's ⋮ menu, starts the game as itself: its own
main menu, story and saves, with no ROME VI on top. Use it to check how the build runs the
game without anything online in the way.

What it leaves out:

- ROME VI's **framework**: no ROME VI menus, chat, pages or scripts in the game;
- the **server**: it joins none, and needs no server to be running;
- **free roam**: you get the game's own main menu and story, as on a console. The intro movies
  are skipped or played as the build's **Skip intro movies** setting says.

What stays the same as **Play**:

- the build's own game client;
- its **shader and pipeline cache**, shared with the build's channel, so what Play already
  compiled is not compiled again;
- its launch options, its game settings (changes you make in the launcher while it runs still
  apply at once), its mouse and keyboard keys and its overlay theme;
- mods stay off.

Your **single-player saves** are the game's own and live in the build's folder, in `data`, apart
from the online saves in `data-online`. Online play never reads or writes them, and single player
never touches the online ones. The game's settings are the same for both.

The item shows only while Developer mode is on, and only for builds that can start this way:
an older build without it needs an update. The game starts this way only from the launcher's
menu, never on its own. Discord shows the build's name, not a server.

## Switch servers in place

Off by default. With it on, pressing **Switch** on another server while you play
([Switching servers](joining.md#switching-servers)) switches without closing the game: the screen
goes black with "Joining *name*", the game leaves the old server, puts itself back as it was
before any server (its vehicles and people, blips, pages, map and weather settings, your look, armour and ammunition,
the camera), starts a fresh script thread for ROME VI, counts what is left,
then joins the new server and shows it once you stand at its spawn. `framework.log` has a line
for each step and a census line ("nothing of the old server is left", or what is still held).

The game still restarts into the new server when the old one gave it streamed files, when the
census finds something left, or when a step does not finish in time. This is a testing setting:
switching in place has not been checked in the game on every kind of server yet.

## A build of your own

If you build ROME VI's game client yourself, the launcher can play it.

1. Turn on Developer mode.
2. On the PLAY page, choose **Add your own build**.
3. Pick your build's package folder. It must hold:

   ```text
   bin\launch.ps1
   bin\larp-multiplayer.exe
   framework\romevi-client.dll
   ```

4. The build appears in the list as **Custom build**, "Your own build · from its folder".

Press **Play** on it, then **Join** a server, as with any build. Its ⋮ menu has
**Choose another folder…** and **Remove from the list**.

What is different about a custom build:

- The launcher **downloads and updates nothing** for it: it plays the folder as it is.
- Its play sessions are **never shared** with the community benchmark.
- It joins only servers that speak the same protocol version as your build.
