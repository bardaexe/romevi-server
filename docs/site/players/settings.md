---
title: Settings
description: The launcher's settings, section by section, and what each one is for.
audience: players
order: 8
section: Playing
---

# Settings

Open **SETTINGS** in the top bar. The sections are on the left.

## General

- **Language.** English is built in. Other languages are packs made by players; what a pack
  leaves out shows in English.
- **Privacy:**
  - **Screenshot mode** shows example names and hides paths, notes and logs, for sharing
    pictures of the launcher.
  - **Share play sessions** sends each session's numbers to the community benchmark (see
    [Privacy](privacy.md#the-community-benchmark)).
  - **What ROME VI records on servers**: **Read** shows the notice you accepted before your
    first join: what the game records while you play on a server, what for, how long it is kept
    and who sees it (see [Privacy](privacy.md#gameplay-telemetry)).
  - **Show what I'm playing on Discord**: your Discord profile shows that the launcher is open, or
    what you play and for how long. On by default.
  - **Show the server on Discord and let friends join**: on a server from the server list, Discord
    also shows its name, logo and how many play there, with a **Join** button (see
    [Joining through Discord](joining.md#joining-through-discord)). A server may add its own text
    and pictures. On by default. Off, Discord shows only that you play online.
- **Updates:** **Check now**, **Update and restart**, **Release notes**, and **Warn before
  updating a project**.

## What servers may do

Under **Settings › General**, and in Home while you play: every answer you gave a server before joining
([What you are asked before you join](joining.md#what-you-are-asked-before-you-join)), and what servers record
now.

- **Recordings running now**: which server records your microphone or your game, and since when. **End** ends
  the recording at once. Nothing in the game shows a recording, so this is where you see it.
- **Each server**: a switch for every answer. A change counts within seconds, also while you play there. What you
  allowed **Only this time** says **This visit**, with **Take back**.
- **Last screenshot**: when the server last took one, or that it never did.
- **Your email address** and **Your about text** are kept on the portal. Switched off, the server gets them no
  more, but what it already got cannot be taken back.
- **Forget this server** removes its answers from your PC, and its next join asks again.

## Account

**Sign in** through your browser, **Sign out**, and **Manage your account**, which opens the
portal.

## Appearance and Library background

How the launcher looks.

## Game and tools

- **Game files:** the folder with `game_scarlett_master.exe` from your own copy of the game.
  **Find** looks for it. ROME VI never downloads game files.
- **On Linux, Windows builds:** ROME VI's builds are Windows programs. **Run Windows builds
  with** picks Proton (recommended: it has what the game needs) or Wine. Plain Wine needs
  vkd3d-proton and DXVK installed in its prefix.

## Voice

How you talk and hear on servers with voice. Every change reaches a game already running within
a second.

- **Voice chat:** off means you neither talk nor hear anyone, on any server.
- **How you talk:** **Hold a key** (push to talk, the default) or **Open microphone** (your
  voice goes out whenever you speak, with **OPEN MIC** showing in the game).
- **Talk key:** press **Change** and then the key or mouse button to hold (any but the left
  button; Esc cancels). N unless you choose another.
- **Microphone** and **Speakers:** the devices the game uses, or **Windows default**. A device
  that is unplugged is replaced by Windows' default until it is back.
- **Microphone volume** (50 to 150 percent) and **Voice volume** (how loud others are, 0 to 150
  percent).
- **Noise suppression:** takes out steady noise around you (fans, keys, hum) before your voice
  goes out. On by default.

## Graphics, Shaders and launch, Controllers

The default graphics every build uses unless you change its own, shader and launch options, and
controller settings (PlayStation 4 and 5 pads, and controller keys). Some switches are marked
experimental: try them one at a time. Each build also has settings of its own on its page.

The game's own settings, the performance overlay, the controls and shader preparation are on each
build's **Game settings** tab, on the PLAY page, and most change while you play (see
[Game settings](builds-and-channels.md#game-settings)). The keys the game's button prompts
show follow the **Controls** page too, while you play (see
[Keys the game shows](in-the-game.md#keys-the-game-shows)).

**Strict handle checks for server pages** (Shaders and launch, on Windows) is on by default.
Server pages run in a sandbox apart from the game, and this setting keeps one extra protection
on that sandbox: if the program that draws the pages ever uses a handle (Windows' reference to a
file, event or other object) that was already closed, it is stopped at once. Some graphics
drivers, seen with NVIDIA's, do that themselves while they set up, so with the setting on server
pages crash again and again and are turned off for the rest of the game. Turn it off only if
that happens to you (see [Troubleshooting](troubleshooting.md#the-game-crashes)). Off, such a
use only fails and the pages go on; the rest of the sandbox stays as it is: no access to your
files or devices, and no network but the sites the server's pages list. It applies the next
time the game starts.

## Storage

Where builds, caches and saves go, **Save Protection**, and the disk space each uses.

**Server assets**: servers can stream their own textures, props, clothing and vehicles to your
game. Choose whether the launcher downloads them before Play:

| Choice | What happens |
| --- | --- |
| **Ask** (the default) | Before you join, the launcher tells you the size of the files and asks ([Joining a server](joining.md#what-you-are-asked-before-you-join)). |
| **Always** | Every server's assets are downloaded before the game starts, and while you play, without asking. |
| **Never** | Nothing is downloaded, and the game takes none from the server. You can still join; you see the game's own things where the server uses its own. |

**Most to keep** (20 GB by default) caps the downloaded files: past it, those used least recently
are removed, and the next server that needs them downloads them again. Servers that use the same
file share one copy. Every file is checked against its hash before the game uses it, files are
kept only in ROME VI's own folder, and no server can send programs or scripts this way.

## Developer

**Developer mode**: see [Developer mode](developer-mode.md).

## About

Who makes ROME VI, the launcher's origins and licence, the legal notice, and a way to support
the team.
