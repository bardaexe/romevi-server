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

The top bar has three pages:

| Page | What it is for |
| --- | --- |
| **PLAY** | The ROME VI builds you can install and play, and each build's game settings (see [Builds and channels](builds-and-channels.md)) |
| **SERVERS** | The server list (see [Joining a server](joining.md)) |
| **SETTINGS** | Everything else (see [Settings](settings.md)) |

With Developer mode on, there is a fourth: MODS.

## Playing and Switch

While the game is on a server, the server list marks it: that server's row reads **Playing**
(and cannot be pressed), and every other server's **Join** reads **Switch**. Switch takes you to
that server; see [Switching servers](joining.md#switching-servers).

## The game's runtimes

A build uses runtimes beside the game for upscaling, frame generation and the like (the Direct3D 12
Agility SDK, DLSS, Streamline, FSR, XeSS, SDL3 and DLSS Ray Reconstruction), each from its
publisher. You never install them yourself: installing, updating or **Fix and verify** on a build
downloads every one it lists and checks each file against the build's own list before it is
placed. Pressing Play puts back any that went missing or changed. A runtime the build already has
is not downloaded again, so an update downloads only those that changed.

If a runtime cannot be downloaded, or the file is not the one the build expects, the job stops and
says which: check the connection and try again. The game does not start without them.

## Updates of the launcher itself

The launcher updates itself, always. It looks for a newer version when it opens, downloads it,
checks it, and restarts into it on its own update screen, once no game and no job runs. If something fails, it
tries again a few times, then the next time you open it. A download that loses the connection,
of the launcher or of a build, waits and goes on where it stopped as soon as the connection is back, after a
restart too; meanwhile you can play what is installed. **Settings › General › Updates** has
**Check now**, **Update and restart** and the release notes. On Linux it tells you of a new version and opens
its page: download it there.

## Where it keeps things

| On Windows | Holds |
| --- | --- |
| `%LOCALAPPDATA%\romevi` | Installed builds, shader caches, saves, logs. The install folder can be changed in Settings › Storage |
| `%APPDATA%\romevi\settings.json` | Your settings |
| `%APPDATA%\romevi\account.json` | Your sign-in (the launcher's own tokens, not your password) |

On Linux the launcher's data is in `~/.local/share/romevi`.

Updates never touch your saves, settings or caches.

## Portraits of characters

When a server shows your characters or puts you on your phone, your game makes a portrait of each
character. It keeps them on your PC, so they are there at once the next time you play:

| You play with | The portraits are in |
| --- | --- |
| The ROME VI launcher | `framework\home\portraits` in the build's folder (**⋮** › **Show in folder**) |
| [ROME VI in your own game runtime](other-launchers.md) | `%LOCALAPPDATA%\ROME VI\mod\data\portraits` |

There is one folder for each server, and no server learns what is in another's. The files are plain
pictures of characters; neither they nor their names say who you are, and they are never sent
anywhere. At most 128 MB are kept, and those not used for longest go first.

You can delete the `portraits` folder whenever the game is closed. Your game makes the portraits
again when it needs them.
