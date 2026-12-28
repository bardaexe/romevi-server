---
title: Builds and channels
description: What a build is, the two channels, installing and updating, and which build can join which server.
audience: players
order: 4
section: Getting started
---

# Builds and channels

A **build** is one version of ROME VI: the game runtime and ROME VI's framework, packaged to run
with your game files. Builds come in **channels**, from the most tested to the newest.

## The channels

| Channel | For |
| --- | --- |
| **Release** | The tested build, for everyone. Start here |
| **Dev** | The team's working build. Only for accounts with the developer role, with Developer mode on |

The **PLAY** page lists the channels on the left. Pick one to see its page.

## Install, update, play

A channel's page has one main button:

- **Install** when you do not have it yet;
- **Play** when it is ready;
- **Update** for the moment a newer build of that channel is out and not installed yet.

Installed builds of Release and Dev update by themselves, always: the launcher looks for newer ones when it
starts and every 15 minutes, and installs them once no game runs. A game you are playing is never
interrupted. Without a connection you play the build you have.

Each build has a version, such as 0.1.32. The launcher checks each download before it installs it.

The **⋮** menu beside the button has:

| Item | What it does |
| --- | --- |
| **Check for updates** | Looks for a newer build now |
| **Reinstall** | Downloads the build again: try it when a build misbehaves |
| **Show in folder** | Opens the build's folder |
| **Uninstall…** | Removes the build. Your saves stay |

## Play goes to the servers

ROME VI plays online. Pressing **Play** on a channel selects that build and takes you to the
server list: "ROME VI plays online: pick a server and press Join." The build you selected is the
one **Join** starts.

## Which build joins which server

A game and a server talk only when they speak the same version of ROME VI's network protocol. If
your build and the server do not match, the launcher says before the game starts which of the
two is older. Servers usually run the Release build's protocol. Use **Release** unless a server says
otherwise.

## Game settings

A build's page has a **Game settings** tab: the game's own settings for that build. Its sections:

| Section | Holds |
| --- | --- |
| **Display** | Window mode, resolution, frame-rate cap, sync, HDR, gamma, and the performance overlay |
| **Upscaling** | The upscaler (DLSS, FSR, XeSS), its mode and render scale, sharpening, frame generation, Reflex, Ray Reconstruction |
| **Quality** | The game's quality levels, texture detail and draw distance |
| **Effects** | Screen effects, motion blur and the first-person view |
| **Controls** | Mouse and keyboard: sensitivity, options, and every key, with a **Reset** |
| **Shaders** | Preparing the game's shaders ahead (see below) |
| **Advanced** and **Experimental** | Memory budgets and options still being tried: change them one at a time |

**Configure for my PC** at the top sets what suits your graphics card, memory and processor.

### Changes apply while you play

You can change game settings while the game runs, and most apply at once: the picture changes
within about half a second. A few are read only when the game starts, such as resolution and HDR;
while the game runs, such a row says "Applies the next time the game starts." Older builds keep
the settings they started with: their page asks you to close the game to change them.

### The performance overlay

**Display › Performance overlay** shows the game's performance in the top-left corner:

| Choice | Shows |
| --- | --- |
| **Off** | Nothing |
| **Simple** | Frames a second, frame time and the 1% low |
| **Advanced** | Also the frame-time graph, the 0.1% low, the longest frame, graphics card and processor load, memory, video memory, and shaders being compiled |

### Preparing shaders

The game makes its shaders while it plays, which can stutter the first minutes in new places.
**Shaders › Prepare shaders now** does that work ahead; the first time takes minutes, later only
what changed. Each channel (Release, Dev, and your own build) keeps one shader cache,
shared by its builds and kept when the channel updates, so a new build reuses what still fits.
**Clear shader cache** empties the channel's. **Prepare before each Play** checks the cache each
time you press Play (if it fails, the game starts anyway), and **Also build the pipelines** goes
further, for the smoothest start. Close the game first.

### Keys in the game

There are no settings menus inside the game: everything is here. The game itself keeps a few
keys with mouse and keyboard: F5 switches the on-foot mode, F6 frees or catches the cursor, F8
changes how steering centres itself, and `[` and `]` lower and raise the aim's sensitivity. The
first-person view has no key: switch it in Settings, Display. F7, F9 and F10 do nothing in the
game itself, so servers can use them.

## Can I have several?

Yes. Each channel installs on its own: with the developer role, you can keep Release and Dev
side by side.
