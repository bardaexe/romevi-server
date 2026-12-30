---
title: Privacy and telemetry
description: What ROME VI records while you play, why, where it goes, how long it is kept, and how to delete it.
audience: players
order: 9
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
while you talk, and that server hands it on at once to the players who hear you. ROME VI never
records it, and a server can only if you allowed it to record your microphone
([What a server may do](#what-a-server-may-do)). The game's log notes only that voice started or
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

To reach a server behind a home router that lets nobody in directly, your launcher and your game first ask a public
address server for your own public address: Cloudflare's (`stun.cloudflare.com`) or Google's
(`stun.l.google.com`). They see your IP address and nothing else of you.

When you leave a server, it learns how: that you quit, went to another server or to single player, or
that your game crashed, with the error code.

## What a server may do

A server gets your picture, your username and your nickname when you join. Everything else it has to ask
for, and the launcher asks you before you join, each thing on its own
([Joining a server](joining.md#what-you-are-asked-before-you-join)). You can join without allowing any of it.
All of it is set to **Allow** when the window opens, except your email address, so look through the rows first. Only
your own press of the button allows anything: closing the window allows nothing, and nothing a server sends can
answer for you.

**Your answers** are kept on your PC by the launcher, for each server or for one visit, as you choose. Your
answers about your email address and your about text are kept on the portal, which holds both. A server that
asks for something learns whether it gets it, and while you play there it is told whether your voice may be
recorded.

**Screenshots.** A server you allow can take pictures of your game whenever it wants, and nothing in the game
shows it. The launcher says when it last took one.

**Recordings of your microphone.** A server you allow can record it while you play there, and your voice
can be in its recordings of other players' games; the launcher does not show when. The server can also play
a recording to other players, who are not told that it is one. People near you can be heard too. Nothing in the game
shows that it records.

**Recordings of your game's picture and sound.** In them are the game's picture, also what a server puts on
your in-game phone, the game's sound with what the server's pages play, and the voices of players who allowed
this server to record their microphone, yours included. Not in them are the voices of everyone else, the
picture of pages a server shows over your game, Home, and other programs on your PC. Nothing in the game shows
that it records.

Screenshots and recordings go to that server, not to ROME VI. Its owner is responsible for them and decides
how long they are kept.

**Your email address and your about text.** The portal sends them to the server, never your PC, and only
while you play there; your email address only once you confirmed it.

**Sites on the web.** A server's pages (its menus, HUDs and phone apps) and its radio load from the server
alone, unless it lists sites on the web. A site you allow sees your IP address and what the pages send it.
One you do not allow cannot be reached.

**Files.** A server's textures, models and map files come to your PC as you allow, within the size you
were shown. The server learns whether your game has them.

**Mods.** A server can need mods, and you join with all of them or not at all. They come from the server or from
the site they are published on, which then sees your IP address. **A mod that is a program can read and send
anything your Windows account can**, which ROME VI cannot prevent; the window says so before you answer
([A server's mods](joining.md#a-servers-mods)). The server learns that your game has its mods. If your game closed
right after loading one, it learns which.

**Changing an answer.** **Settings › General › Privacy** in the launcher, and Home in the game, list every
server with your answers and the recordings that run now, each with **End**
([What servers may do](settings.md#what-servers-may-do)). A change counts within seconds, also while you
play. It does not take back what a server already has: a screenshot, a recording, your email address.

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
