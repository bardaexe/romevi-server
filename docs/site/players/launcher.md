---
title: The launcher
description: Download and install the launcher, sign in, point it at your game files, and keep it up to date.
audience: players
order: 2
section: Getting started
---

# The launcher

The launcher is the ROME VI program you open to play. It installs ROME VI's builds, keeps them
and itself up to date, signs you in, lists the servers, and starts the game.

## Download and install

1. Sign in on the portal at [portal.romevi.net](https://portal.romevi.net).
2. Open **Downloads** (under Play in the sidebar).
3. In the **Launcher** section, download the file for your system:
   - **Windows:** the installer. Run it. It also installs Microsoft's WebView2 if your Windows
     lacks it.
   - **Linux:** the AppImage, or the `.deb` package for Debian and Ubuntu.

Each download shows a SHA-256 checksum (**Copy SHA-256**) if you want to check the file.

## Sign in

1. Open **Settings › Account**.
2. Press **Sign in**. Your browser opens the portal.
3. Sign in there and approve the launcher.

The launcher now says "Signed in as" and your username. Your password is never typed into the
launcher. The portal's **Account** page lists every launcher signed in to your account, and can
sign one out.

## Point it at your game files

ROME VI starts **your own copy** of the game.

1. Open **Settings › Game and tools**.
2. Under **Game files**, choose the folder with `game_scarlett_master.exe` from your copy of the
   game, or press **Find** to let the launcher look for it.
3. The status should read **All game files found**.

Until then, a build's page says "Playing needs your own game files."

## The window

The top bar has four pages:

| Page | What it is for |
| --- | --- |
| **PLAY** | The ROME VI builds you can install and play, and each build's game settings (see [Builds and channels](builds-and-channels.md)) |
| **SERVERS** | The server list (see [Joining a server](joining.md)) |
| **SYSTEM** | The runtimes the game uses, and this PC's driver settings (see [The System page](#the-system-page)) |
| **SETTINGS** | Everything else (see [Settings](settings.md)) |

With Developer mode on, there is a fifth: MODS.

## The System page

**SYSTEM** checks the runtimes a build uses: the libraries beside the game for upscaling, frame
generation and the like, each from its publisher. Pick the build at the top. Each runtime shows:

| State | Meaning |
| --- | --- |
| **Verified** | Every file is there and matches what the build expects |
| **Needs repair** | A file is missing or changed; the row names which |
| **Not installed** | An optional runtime you have not installed |

**Repair** downloads that runtime again from its publisher, **Repair all** does every one that
needs it, and **Verify all** checks them again. Every download is checked before anything is
placed, and nothing changes while the game runs.

**Optional** runtimes are not installed with the build. **DLSS Ray Reconstruction** is one: the
game's Ray Reconstruction setting needs it, on NVIDIA graphics cards. Press **Install** to add it.

**This PC** has **NVIDIA shader heap**: it gives the game a larger shader heap in the NVIDIA
driver, so it does not stop right after the loading screen. It asks for administrator rights.

## Updates of the launcher itself

The launcher checks for its own updates. **Settings › General › Updates** has **Check now** and
**Update and restart**, and the release notes. When an update is required to keep playing, the
launcher shows an update screen when it opens and installs it.

## Where it keeps things

| On Windows | Holds |
| --- | --- |
| `%LOCALAPPDATA%\romevi` | Installed builds, shader caches, saves, logs. The install folder can be changed in Settings › Storage |
| `%APPDATA%\romevi\settings.json` | Your settings |
| `%APPDATA%\romevi\account.json` | Your sign-in (the launcher's own tokens, not your password) |

On Linux the launcher's data is in `~/.local/share/romevi`.

Updates never touch your saves, settings or caches.
