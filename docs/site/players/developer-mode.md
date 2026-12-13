---
title: Developer mode and custom builds
description: Turn on Developer mode, play the Dev channel, and run a ROME VI build of your own from its folder.
audience: players
order: 5
section: Playing
---

# Developer mode and custom builds

Developer mode is for the ROME VI team and for people who build ROME VI themselves. Most
players never need it.

## Turning it on

Open **Settings › Developer** and turn on **Developer mode**. It needs a ROME VI account with the
developer role: without one the launcher says "Needs a ROME VI account with the developer role."

With it on, the launcher shows:

- the **Dev** channel on the BUILDS page;
- the **MODS** page in the top bar;
- **Settings › Mods** and **Settings › Network**, and the build tools under **Game and tools**;
- **Run in console** in a build's ⋮ menu, which shows the game's output in a window as it runs;
- **Add your own build** on the BUILDS page.

## A build of your own

If you build ROME VI's game client yourself, the launcher can play it.

1. Turn on Developer mode.
2. On the BUILDS page, choose **Add your own build**.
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
