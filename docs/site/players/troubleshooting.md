---
title: Troubleshooting
description: What to do when the game will not start, crashes, or will not join, on Windows and on Linux, and how to send a problem report.
audience: players
order: 10
section: Help
---

# Troubleshooting

## First checks

1. **Is the launcher up to date?** Settings › General › Updates › **Check now**.
2. **Is the build up to date?** On its page, ⋮ › **Check for updates**.
3. **Are your game files found?** Settings › Game and tools › Game files should say **All game
   files found**. "The drive with your game files is not connected" means the folder is on a
   drive that is not plugged in.
4. **Are you signed in?** Settings › Account should say "Signed in as" and your name.

## The game will not start

- **Nothing happens on Join.** Make sure a build is installed and selected: press **Play** on a
  channel, then **Join** a server.
- **A download says it waits for the connection.** It goes on by itself where it stopped. **Stop** ends it;
  what came already is kept for the next try.
- **Launcher 3.0.0 does not update itself.** That version gives up when its own update takes longer
  than 30 seconds. Download the newest launcher once from **Downloads** on the
  [portal](https://portal.romevi.net/downloads) and start that one: from then on updates go on by themselves.
- **A build behaves strangely after an update.** ⋮ › **Reinstall** downloads it again. Your saves
  stay.
- **"The game is already running or still closing (a game process exists)."** A game from your
  builds is still running, often without a window: it is still starting, or it hangs after its
  window closed, or the launcher was closed and opened again while it ran. The launcher never
  starts a second game. Wait a moment and press **Play** again; if it stays, end the game in
  Task Manager (the launcher only ends a game it started itself).

### "The game did not start the last times"

When the game closed before reaching the world two times in a row, without you stopping it and
without a reason from a server, the launcher's next start is a **safe start**. It says how far
the game got the last time (the process, the window, the in-game layer, the join, or the world)
and starts the game without the in-game layer: the pages, name plates and notices of servers do
not show, and nothing else changes.

- If the safe start reaches the world, the next start is a normal one again. If that one fails
  too, the start after it is safe again.
- If the game starts in the safe start but not in a normal one, press **Fix** and verify the
  build: a damaged file of the in-game layer is the usual cause. If it stays, send a problem
  report (below).
- A server refusing you (full, banned) is not a failed start and never leads to a safe start.

## The game crashes

- **Right after the loading screen, with 0x887A0005, on an NVIDIA card.** In the build's own
  settings on its page, **NVIDIA shader heap** › **Set** raises the driver's shader heap for that
  build. Windows asks for administrator rights once.
- **Out of memory, on a 16 GB PC.** **Memory saver**, in the same place, gives idle memory back to
  the system sooner. "Very light" also caps textures, for 8 GB graphics cards. **Lower stream
  budget** helps a graphics card whose memory fills up.
- **The game closes with exit code 69.** It was not on the server: it could not join, or it lost
  the server for more than 60 seconds, or the launcher. The launcher says why; see [Joining fails](#joining-fails).
- **The game closes at once with exit code 70.** ROME VI's own memory for game calls ran out.
  That is a bug in ROME VI: send a problem report.
- **Server pages keep disappearing, or never show.** Pages (a server's menus, HUD and other
  screens over the game) are drawn by a separate program, `romevi-nui.exe`. When it fails, the
  game starts it again and the pages load again. After five failures in ten minutes it waits a
  minute before the next try, then two, four, and at most five minutes; once a start runs five
  minutes, the count starts over. `framework.log` (see [Logs](#logs)) says what happened, a
  line starting `pages (NUI):` each time:
  - "the host failed to start: it ended (code 0xc0000008 ...)": your graphics driver (seen with
    NVIDIA's) crashed it while it started. Turn off Settings › Shaders and launch › **Strict
    handle checks for server pages** and start the game again. Leave it on otherwise: it is an
    extra protection, and the rest of the pages' sandbox stays either way.
  - "the host's main loop has not turned for ... s (step ...)", then "turns again": the program
    waited for the processor. It runs above normal priority so this stays short; if it keeps
    happening, close other busy programs.
  - "the host got no processor time or froze" or "the host's main loop stopped for ... s while
    ...": it stopped answering and was started again. Send a problem report with
    `framework.log` if it happens more than once.
  - "they failed 5 times in ten minutes, so the next try is in 60 s": the wait above. The pages
    come back by themselves after it.
- **Near other players' cars and people.** ROME VI guards about thirty places in the game's own
  code where it can crash when a car or person another player brought along is being made or
  removed. Each guard checks the game's code first and stays out when it is not exactly what it
  expects. `framework.log` lists them when the game starts, a line starting `crash guard` each:
  "the guard is in" is normal; a guard that says "no guard" is not protecting you. Send a problem
  report with `framework.log` if the game crashes near other players.
- **Only on one server.** A server can run anything its resources ask of your game. Try another
  server; if the crash only happens on that one, tell its owner.

## The connection to the server is lost

When the game loses the server (your internet drops for a moment, the server is closed or
restarts), you hear of it within a few seconds, and the game tries to get back on by itself once a
second. The launcher, the overlay and your Discord status also stop saying that you play there.

- **For the first 5 seconds** the game stays in view, with a small line at the top: **Connection
  lost** · **Reconnecting…**. Most losses are over by then, and the line just goes.
- **After that** the camera pulls out into the sky and the game's own loading screen is up, as on a
  join. A card says how many seconds are left of the 60 the game has to get back on. You do not need
  to do anything; **Leave** ends it earlier.
- **Back within 60 seconds:** the camera comes down where you were, if the server still holds your
  place, which it does for 60 seconds. Were you flying, you stand on the ground, the roof or the water
  below; you are not put back into the vehicle. If the server restarted, you join it again as a new player, at
  its spawn. Either way its pages start afresh.
- **Not back after 60 seconds:** the card says why: "The connection to the server was lost.", or that
  the portal could not be reached, or that your internet connection is down. Choose **Try again** for
  another 60 seconds, or **Leave**.
- **Removed by the server** (kicked or banned): the same card shows the server's own reason, with
  **Leave** alone. Take the time you need to read it.
- **The buttons** work with the mouse, with Tab, the arrow keys and Enter, and with a controller (the
  left stick moves the cursor, A presses). The game's pause menu closes by itself when there is
  something for you to see.
- **What Leave does:** a game started by the ROME VI launcher closes with exit code 69, and the
  launcher shows the reason. A game started by another launcher, with ROME VI in it as a mod, starts
  again in single player, as when you leave a server.
- **The ROME VI portal has to answer too.** Nobody gets on a server while it cannot be reached.
  The game then waits and asks again every second, and goes back on once the portal answers.
- **The launcher must stay open** while the game reconnects: it signs you in again when the
  server needs it.

## Joining fails

The message says why. [Joining a server](joining.md#when-joining-fails) lists each one and what
to do.

**Could not reach the server … Some networks block UDP.** ROME VI talks to servers over UDP
only. When no server works for you, your network probably blocks UDP: some workplaces, schools,
hotels and public Wi-Fi do, and some VPNs. Try another network (a phone's hotspot, say), or
turn the VPN off. When only one server fails, its owner has not opened its port; tell them.

Some network drivers, VPNs and routers lose the game's packets because of how it tunes its
connection. When a first try hears nothing back, the game tries once more by itself in a simpler
way, so a server that is down takes about twice as long to say so. Nothing is yours to set; the
game's log says which way connected.

If you are dropped as soon as you close the launcher: that is expected. **The launcher must stay
open** while you play online.

## The loading screen stays long after joining

When you join, the game's loading screen stays up until you stand at your spawn as your
character, with the ground around you loaded: up to a minute after the game itself has loaded on
a slow PC. ROME VI takes it down after a minute whatever is still missing.

If it stays about a minute on **every** join, the server never puts you at a spawn, or your game
cannot finish something under the loading screen. Open `framework.log` ([Logs](#logs)) and look
for the line that starts with `join: the loading screen comes down`: a warning there names what
was still awaited (the story, your character, the spawn, or the ground). Send that line to the
server's staff.

## On Linux

ROME VI's builds are Windows programs. The launcher starts them through Proton or Wine.

1. Open **Settings › Game and tools › Windows builds**.
2. Under **Run Windows builds with**, choose **Proton**. It turns the game's DirectX 12 into
   Vulkan with vkd3d-proton.
3. With plain Wine instead, install vkd3d-proton and DXVK in its prefix.

Things that differ under Proton or Wine:

- Pages that play MP4 video may show no picture: Proton and Wine often lack Windows' H.264
  decoder. Servers that use WebM video are not affected.
- Recordings of your game (once you allow them) are made in a simpler format, Motion JPEG, where
  Windows' H.264 encoder is missing: the picture is smaller, and your upload is used no more than
  on Windows. This was never tried on Proton or Wine.
- Some of Windows' extra protections around server pages are not there; ROME VI's own rules still
  apply.

## A server's menu holds the keyboard or mouse

A server's page (a menu, a shop, a chat box) can take your keyboard and mouse while it is open;
it usually closes with Escape or a Close button. If one does not let go (it shows nothing, or its
Close does nothing), **hold Escape for 5 seconds**. Every server page lets go of the keyboard and
mouse at once, and the game has them again. A short press of Escape still goes to the page as
usual.

`framework.log` (see [Logs](#logs)) then says `Escape held 5 s: the keyboard and mouse were taken
back from the page of` and the resource's name. If it happens often on one server, tell its
owner which menu it was.

## A game setting did not change

- Look under the row on the build's **Game settings** tab. "Applies the next time the game
  starts" means the game reads that setting only when it starts: close the game and press Play
  again.
- If the tab asks you to close the game to change settings, the build is older than live
  settings: update it on the PLAY page.
- If Ray Reconstruction says its runtime is missing, press **Fix and verify** on the build's
  page: it installs every runtime the build lists again.

## The game shows a button instead of a key

A prompt shows a controller button when no key fits it: the button has no key on the build's
**Game settings** tab, **Controls**, or its key has no cap to draw (a rare key of some
keyboards). Set a key for that button, or another key. If every prompt shows controller
pictures, check **Button prompts** on the same page: with **Automatic**, a controller that sends
input (a stick that drifts, a pad left on a button) counts as the device you used last; choose
**Keys** there. See [Keys the game shows](in-the-game.md#keys-the-game-shows).

## Nobody hears me, or I hear nobody

- The server must have voice: on a server without it the game's log says `voice: off (this
  server has no voice)`.
- In the launcher's **Settings › Voice**, **Voice chat** must be on. Check the talk key and the
  microphone and speakers chosen there; **Windows default** uses the devices Windows uses.
- With push to talk, hold the key while the game is in front, with no menu or page open. With
  the open microphone, **OPEN MIC** must show in the game's corner.
- Windows' **Settings › Privacy › Microphone** must let desktop apps use the microphone.
- Others hear you only within your range (a server sets it) and in the same part of the world.
- A server's resource may have muted a player for you, or you for them.

## Logs

- **The launcher's job logs** (install, update, play): `%LOCALAPPDATA%\romevi\logs`.
- **The game's ROME VI log**: `framework.log`, in the build's folder under
  `framework\home\`. Open the build's folder with ⋮ › **Show in folder**.

Server staff may ask for `framework.log` when a server's page or in-game function misbehaves in
your game.

## Send a problem report

When an install, update or game session fails, the build's activity shows **Report this
problem**. "Names and folders are removed from the log, and you read the report before anything
is sent."

1. Press it, and add what you did and what you expected (optional).
2. Read what will be sent.
3. Press **Send report**. It becomes a support ticket: "Report sent as ticket #…".

Staff answer on the portal, under **Support**.

## Still stuck

Open a ticket from the portal's **Support** page, with what you did, what happened, and your
`framework.log` if the game was running.
