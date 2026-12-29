# ROME VI

ROME VI is a multiplayer mod for GTA VI: play on servers run by the community. In single player it
changes nothing in the game.

## Install

**With the Vice Mods app:** install a mod loader for your game runtime there (for example VODKA Mod
Loader), then ROME VI, and start the game from the app.

**By hand:** close the game and copy everything in this package's folder `native`, that is `romevi.dll`
and the folder `romevi`, into your runtime's `mods` folder. Keep the two together.

Press **Home** in the game to open ROME VI. You need a free account (18 or older) from
https://portal.romevi.net.

Do not install ROME VI both ways, or beside the `romevi.dll` from romevi.net: only one of them runs.

## Updates

New versions come only through Vice Mods. This package holds the whole mod. It has no updater: it does
not look for, download or replace any part of itself. When a server needs a newer version, ROME VI says
so, and you update it in Vice Mods.

## What it does on the network

- **api.romevi.net and portal.romevi.net:** signing in, friends, messages, the server list, pictures and
  your tickets for joining servers.
- **The server you join**, over the internet or your home network: the game's traffic, your voice while
  you talk, and the server's own scripts, pages and files, which run on your PC while you play there.
- **To reach a server behind a home router:** relays, and an address server that tells the game its own public
  address: Cloudflare's (`stun.cloudflare.com`) and Google's (`stun.l.google.com`), or others the server names.
- **Mods a server needs:** downloaded from the site they are published on or from the server, only after
  you allowed them. Mods that are programs run with all your rights; ROME VI cannot check them.
- **Web sites a server names:** only after you allowed them.
- **Gameplay records:** on servers your position, actions, shots, hits, damage and deaths, linked to your
  account, go to ROME VI to detect and prevent cheating. They are deleted after 90 days. Chat, typing and voice are not
  part of it. You accept this before your first server; without it you cannot play on servers.

The Discord app on your PC is told what you play; you can turn that off.
Everything about your data: https://docs.romevi.net/players/privacy

## Remove it

Remove it in the Vice Mods app, or delete `romevi.dll` and the folder `romevi` from `mods`. Your settings
and logs are in `%LOCALAPPDATA%\ROME VI`.

## Licence

`romevi.dll` and `romevi.exe` are GPL-3.0-or-later. Other parts are source-available, which is not open
source: see `LICENSE`, and `SOURCE.txt` in the version's folder.

Not affiliated with or endorsed by Rockstar Games or Take-Two Interactive.
