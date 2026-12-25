---
title: Joining a server
description: Find a server, join it, open server links from the web, and what each refusal message means.
audience: players
order: 5
section: Playing
---

# Joining a server

## The server list

Open **SERVERS**. The **Server list** shows "every listed server that is online now", with how
many play on each.

- **Search servers** filters by name.
- The tags beside the search (roleplay, racing, …) filter by kind.
- Each row has the server's name, its owner, its tags, its players and slots, and **Join**. A
  full server shows **Full**.

Click a server's name to open its page: its description, **Players**, **24-hour peak**,
**Upvotes**, **Region**, how long it has been **Online**, **Copy link** to share it, and
**Open in browser** for its page on the portal.

## Join

1. Make sure a build is selected (press **Play** on a channel first: see
   [Builds and channels](builds-and-channels.md)).
2. Press **Join**. The first time, the launcher shows what ROME VI records while you play on
   servers: press **Accept and continue** to go on (see
   [Privacy and telemetry](privacy.md#gameplay-telemetry)). It asks again only when that text
   changes, whichever way you join. Then the launcher says "Starting ROME VI…" and starts the game. A server with its
   own textures, props or vehicles first has them downloaded ("Downloading the server's
   assets (1.8 GB)", with a bar), as your **Server assets** setting allows
   ([Settings](settings.md#storage)); by default the launcher [asks you first](#before-a-servers-files-are-downloaded).
   The next time, only what changed is downloaded.
3. The game loads as usual, and its loading screen stays up until you stand where the server
   puts you, as your character: ROME VI ends the game's story under it (its opening cutscene
   never plays, its missions leave and no new ones start), makes your character and waits for
   the ground around you. On a slow PC this can take up to a minute after the game itself has
   loaded. The server's screens and pages appear once the loading screen is gone. A server whose
   own screen comes before your spawn (choosing a character, for example) shows it as soon as
   the loading screen goes; after it, the screen turns black for a moment and you stand at your
   spawn. The pause menu and the map work as usual.

**A server may hold you while you connect**: it checks your account, or you wait in its queue.
Its words then show in a dark panel over the loading screen (`Position 4 of 12`, `Checking your
account…`, or `Connecting to the server…` when it says nothing), with a percent below when it
gives one. You take no slot while you wait, and you may wait as long as the server's queue
lasts. Close the game to leave the queue. If your connection drops while you play and the
server holds you again on the way back, the 60 seconds the game has to get back on wait too.

**Keep the launcher open.** It holds your connection to ROME VI. Closing it leaves the server.

## Before a server's files are downloaded

When a server streams files your PC does not have yet, the join waits, and the launcher comes to the
front with **Download this server's files?** It shows the server's name (as the server list has it,
or its address on your home network), how much there is to download and in how many files, the
server's files in all, and the free space on the drive they go to.

| Choice | What happens |
| --- | --- |
| **Allow once** | The files are downloaded and you join. The next join asks again if there is something new to download. |
| **Allow for this server** | The same, and the launcher remembers it: later joins download without asking until the server's files in all are larger than now. Then you are asked again, with the new sizes. |
| **Join without them** | Nothing is downloaded, and the game takes none of this server's files. You see the game's own things where the server uses its own. |
| **Cancel** | Nothing is downloaded and you do not join. Closing the question does the same. |

- **Never more than you agreed to.** What is downloaded stays within the size you were shown. If the
  server has other files by the time you answer, you are asked again.
- **Take your time.** The join waits for your answer, and connects to the server again afterwards.
- **Stop**, while a game starts, ends the download and the join with it. What is there already is kept, and
  only the rest is downloaded next time.
- **Nothing is asked** when your PC already has every file, or when **Server assets** is **Always** or
  **Never**.
- **From one server to another** it asks the same way: you stay where you are until you answered and the
  files are there. The same goes for a game another launcher started
  ([Other launchers](other-launchers.md)).
- **What the files are:** textures, models and map files. Every file is checked before the game uses
  it, and no server can send programs.

A server can also bring new files while you play: then
[the game asks](in-the-game.md#a-servers-files-that-arrive-while-you-play). The launcher's command
line cannot ask: it uses your remembered answer, or starts without the files and says so in its log.

## Servers behind a router

Some servers in the list run on a PC whose owner has not opened a port. Joining one works the
same: the ROME VI portal tells the server where your game is, the server lets you in through its
router, and your game connects. This needs your launcher signed in, and your address goes only
to that server, when you join it. It works with most home networks; if it says "Could not reach
the server", your own network (some mobile networks do this) does not allow it, and the owner
has to open the port.

## On this network

Servers on your own PC or your home network show under **On this network** in the server list
while they run, even when they are not in the public list and no port is open. Join works as for
any server. These entries come from the servers themselves, so your game still checks each
server's key when it joins: a server that names a page on the portal must match it.

A virtual network counts too: when you and the server's PC are in the same Radmin VPN, Hamachi
or ZeroTier network, the server shows under **On this network** while you are connected to it,
and you join it there. If it does not show, the server's owner checks their firewall and
settings ([Virtual networks](../owners/server-toml.md#reach)). Networks that carry no broadcasts,
such as Tailscale, do not show servers in the list.

## Links from the web

A server's page on the portal can open the launcher. The launcher asks first: "Join *name*?",
with **Join** and **Not now**. Nothing starts until you press Join.

## Your name in the game

Your in-game name is made from your nickname on the portal: letters, digits, `-` and `_`, up to
20 characters, with spaces turned into `_`. When nothing usable is left, or the server blocks a
word in it, you are called `Player`. When someone on the server already has your name, a number
is added to yours. Change your nickname on the portal's **Profile** page.

## Switching servers

While you play on a server, that server's row reads **Playing**, and every other server's
**Join** reads **Switch**. Press **Switch** to go to another server: the launcher asks once
"Leave *this server* and join *that one*?" (tick **Don't ask again** to skip it from then on).
Before anything changes, the launcher checks that the new server can take you (it is online,
on your version, has room, and the ROME VI portal answers). If it cannot, you stay where you
are and the launcher says why.

The launcher then closes the game and starts it again into the new server. Nothing of the old
server comes with you: its pages, its screens, its vehicles and people, its blips, its streamed
files, its settings for the map, the weather and the clock, and the look it gave you all stay
behind.

With the developer setting **Switch servers in place** (see
[Developer mode](developer-mode.md#switch-servers-in-place)), the game switches without
closing: the screen goes black with "Joining *name*", the game leaves the old server and puts
itself back as it was before any server, then joins the new one and shows it once you stand at
its spawn. Some switches still restart the game:

- the old server gave the game streamed files (textures, props, vehicles): the game keeps those
  until it closes;
- something of the old server could not be taken back (the game then says "Restarting the
  game to join *name*", and the launcher restarts it);
- the switch did not finish in time.

## Leaving

Open ROME VI over the game and press **Leave the server**, or quit the game. A game you started from
ROME VI's launcher closes, and the launcher with its server list is in front of you again. A game you
start with another launcher goes [back to your story](other-launchers.md#joining-a-server-and-coming-back).

## When joining fails

The game closes and the launcher says why: you never end up playing alone in a game that is
not on the server. A game started by another launcher, with ROME VI in it as a mod, shows the
reason and starts again in single player instead. Some reasons are known before the game starts (a server on another version
of ROME VI, the portal out of reach): the launcher says so at once, and the game is not started.

| Message | What to do |
| --- | --- |
| Could not reach the server at … It may be off, or its UDP port is not open to the internet. Some networks block UDP. | The server is not running, or its owner has not opened its port. If other servers fail the same way, your network may block UDP (some workplaces, schools, hotels and public Wi-Fi do): try another network |
| Too many tries. Wait a minute. | You joined servers behind a router many times in a minute. Wait, then join again |
| This server's identity does not match what the ROME VI portal lists. You were not connected. Try again in a minute; if it stays, tell the server's owner. | The game checks every server it joins against the ROME VI portal, and this one did not match, so nothing was sent to it. If the server just moved, it matches again within a minute |
| Update the ROME VI launcher to join this server. | Your launcher is too old to join this server. Update it (**Settings › General › Updates**, **Update and restart**), then join again |
| the server is full | Try again later, or another server |
| This server runs a newer version of ROME VI than your game (…). Update your build on the Builds page, then join again. In a game you start with another launcher ROME VI updates itself: close that game and start it again. | Your game is older than the server. Update your build on the **Builds** page. If you play with [ROME VI in your game runtime](other-launchers.md), close the game and start it again: it takes the new version then |
| This server runs an older version of ROME VI than your game (…). It can be joined once its owner updates it. | The server has not been updated yet. Only its owner can do that: wait, or pick another server |
| Your game and this server run different versions of ROME VI. Update your build on the Builds page, or, when you start the game with another launcher, close it and start it again. If ROME VI is already the newest, the server's owner has to update the server. | The game was started and the server refused its version. Servers only take a game of the same version. Do what the message says; if yours is the newest, the server is behind |
| The ROME VI portal cannot be reached, so no server can be joined right now. Check your connection and try again in a few minutes. | Every join goes through the ROME VI portal. Check your internet connection; if it works, the portal is down for a while: try again later |
| The connection to the server was lost. | The server closed or restarted, or your connection dropped, and it did not come back within 60 seconds. Check your internet connection, then join again |
| ROME VI's connection to the server failed. | A fault in ROME VI ended the connection. Join again, and send a problem report |
| The ROME VI portal cannot be reached, so the game could not join again. | Your connection to the server was lost, and the portal could not be reached for the 60 seconds the game had to get back on. Join again once the portal is back |
| Your internet connection is down, so the game could not get back on the server. | Your connection to the server was lost, and your internet did not come back within 60 seconds. Check it, then join again |
| Keep launcher open to play online. | Open the launcher again and join from it |
| the sign-in ticket is not valid or has expired | Join again from the launcher. If it keeps happening, sign out and in again in Settings › Account |
| You were removed from this server by an administrator. | You were kicked. You may join again unless banned |
| You were removed from this server: … | You were kicked, for the reason shown. You may join again unless banned |
| This server did not let you in. | The server refused you (a whitelist, a ban of its own, a queue closed). Its own words show instead when it gives some. Ask its staff |
| The server is busy. Try again. | The server had too much to do to decide on you. Join again |
| This account is banned from this server. | Only that server's staff can lift it |
| Your game did not leave the story for free roam. Restart it from the launcher. | The game took too long to reach free roam. Close it and join again |
| script resource is unavailable | The server is restarting something. Try again in a moment |
| script event rate exceeded | Your game sent the server too much at once. Join again |

A server that does not show up in the list is not running, not listed by its owner, or cannot
reach ROME VI. Only its owner can fix that.

## Joining through Discord

While a friend plays on a server from the server list, their Discord profile shows a **Join**
button. Press it, and your ROME VI launcher opens and joins that server at once. It is the same as
pressing **Join** in the launcher: you need to be signed in, with ROME VI installed, and a server
that is full or closed to you says so.

- To invite someone, press **+** beside the message box in a Discord chat and pick the invite to
  ROME VI. Whoever presses **Join** on it joins the server you play on.
- If you are playing on another server, the launcher asks before you leave it.
- The button is missing while the server is full, and on servers that are not in the server list.
- The first time, open the ROME VI launcher once before you press **Join**, so Discord can find it.

You decide whether your own profile shows the server and the button: **Settings › General ›
Privacy › Show the server on Discord and let friends join**.
