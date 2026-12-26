---
title: Privacy and telemetry
description: What ROME VI records while you play, why, where it goes, how long it is kept, and how to delete it.
audience: players
order: 8
section: Your data
---

# Privacy and telemetry

This page explains, in short, what ROME VI records about you. The full policy is on the portal:
[portal.romevi.net/privacy](https://portal.romevi.net/privacy).

## Gameplay telemetry

**You read it and accept it first.** Gameplay telemetry is part of the terms of playing on ROME VI
servers. Before you join your first server, the launcher shows what is recorded, what for, how long
it is kept and who sees it, and you press **Accept and continue** or **Not now**. With **Not now**
you cannot play on servers and nothing is recorded; the rest of the launcher works as before, and
you can accept later, the next time you join. The launcher has no setting that turns recording off.
When the text changes, the launcher asks again before your next join. To read it again:
**Settings › General › Privacy › What ROME VI records on servers**.

**What is recorded.** While you play on a ROME VI server, the game records what your player
does:

- your position and heading, ten times a second;
- your actions: shooting, aiming, melee, reloading, changing weapons, jumping, climbing,
  falling, getting in and out of vehicles, picking things up, using doors, and explosions and
  fires you cause;
- the path of every shot you fire;
- what your shots and blows hit: what, with which weapon, where on the body, from how far;
- the damage you give and take, and your deaths;
- the server's decisions on these.

Each record is kept with the time, the server and your game's version, and names the ROME VI
accounts of other players it involves. It is linked to your ROME VI account. Your chat, what you type and your voice are not part of it.

**Your voice.** On servers with voice, your game sends your voice to the server you play on
while you talk, and that server hands it on at once to the players who hear you. Nothing records
it: not your game, not the server, not ROME VI. The game's log notes only that voice started or
stopped and how many pieces of sound it sent and received, never your devices' names or what was
said.

**Why.** To detect and prevent cheating, including building ROME VI's future anti-cheat, which
needs to know what real play looks like.

**How it travels.** ROME VI's own code in the game sends it straight to ROME VI, about once a
minute, signed in as you. It does not pass through the server you play on, and **that server's
owner cannot read it, change it or add to it.**

**Who sees it.** The ROME VI team. It is stored for ROME VI by Cloudflare, and it is never sold.

**How long.** It is kept for **90 days** and then deleted automatically.

## Your connection to a server

Everything between your game (and your launcher) and a server is encrypted. Before it sends
anything, the game checks that the server is the one the ROME VI portal lists, by the server's
key; a server that cannot prove it gets nothing, not even your sign-in. The server you play on
sees your IP address, as any server you connect to does.

## Sites on the web a server's pages and radio reach

A server's pages (its menus, HUDs and phone apps) load from the server alone, unless they list
sites on the web, and a server's own radio station plays from a site on the web. The first time a
server's pages list a site, or its station plays from one, the game asks you whether it may be
reached: the prompt names the server and the sites, and you tick the ones you allow. Those sites
would see your IP address and anything the pages send them. Until you allow a site, the pages
cannot reach it and the station is silent, and **Allow none** keeps them all out. Closing the
prompt asks again the next time you join.

Only your click on that prompt answers it: nothing a server sends can answer for you, and the
server is never told what you chose. Your answers are kept on your PC by the launcher, for each
server. **Settings › General › Privacy › Sites servers' pages may reach** lists them, and
**Forget** takes one back; a server's pages and radio then lose that site at once, and you are asked again
the next time.

## Screenshots servers take

A server may ask for a screenshot of your game. The first time it asks, the game asks you: the
prompt names the server, the resource that asks and the reason the server gives (marked as the
server's own words). **Allow for this server** lets it take screenshots from then on, **Only this
time** allows this one, and **Don't allow** refuses it; tick **Don't ask again for this server** to
refuse it for good. Closing the prompt, or not answering within a minute, refuses it for this
play session.

Only your click on that prompt answers it: nothing a server sends can answer for you, and the
server is never told what you chose, only whether it got a screenshot. Each screenshot taken
shows a notice in the top-left corner for a few seconds, and is sent only once that notice was
shown. Your answers are kept on your PC by the launcher, for each server. **Settings › General ›
Privacy › Screenshots and recordings servers may take** lists them, and **Forget** takes one back;
the game hears it within a couple of seconds and asks you again the next time.

## Recordings servers make

A server may ask to record your microphone or your screen. The game asks you first, the same way
as for screenshots, and the prompt says it is a recording; you answer for your microphone and your
screen apart. While it records, **REC MIC**, **REC SCREEN** or **REC MIC + SCREEN** shows in the
top-left corner of the game with the key that stops it: hold **F10** for a second to end every
recording at once. A screen recording holds only the game's picture (no pages, no sound) and
only while that sign shows. Your microphone opens for it without the talk key, and nothing of it is sent
to other players. A recording also ends when you take your answer back in the launcher (within a
couple of seconds), when you turn voice off (for your microphone), when you leave the server, and when the game cannot
show its sign for ten seconds (minimised). The server keeps the recording as a file.

## The community benchmark

When you finish playing a ROME VI build, the launcher sends that session's numbers to ROME VI's
community benchmark under your account: frame rate, memory, how it ended, the game settings, and
your graphics card, processor, memory and system version. Names and folders are removed. The
portal publishes the results without names.

To stop sending, turn off **Settings › General › Privacy › Share play sessions**. You can remove
what you already shared from the portal's **Account** page. Custom builds never share.

## Problem reports

The launcher's problem-report button builds the report on your PC and shows it to you first.
Only when you press **Send** does it go to ROME VI support, as a ticket in your account's name.
Names and your folders are removed before anything is sent.

## Discord

With **Show what I'm playing on Discord** on, the launcher tells the Discord app on your PC (and
only it) what you play. Discord shows it to others as your Discord privacy settings allow.

With **Show the server on Discord and let friends join** on as well, a server from the server list
also shows its name, its logo and how many play there, with a **Join** button, and the server may
add its own text and pictures. Anyone who sees the button can join the same server without asking
you: Discord passes on only the server's public id, never an address or anything of your account.
A server that is not in the server list, such as one on your PC or your home network, is not
named.

Turn either off in **Settings › General › Privacy**.

## Deleting your data

On the portal, **Account › Delete account** deletes your account and everything in it: your
servers, assets, tickets, sessions, benchmark results and gameplay telemetry. It cannot be
undone. The security log keeps its entries, no longer linked to you, until they expire (400
days).

## Questions

Open a ticket with ROME VI support from the portal's **Support** page.
