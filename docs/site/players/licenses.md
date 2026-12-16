---
title: License
description: ROME VI is free software under the GNU General Public License. What that lets you do, what it means for your resources, where the source code is, and what the GPL does not cover.
audience: players
order: 10
section: About ROME VI
---

# License

ROME VI is **free software**. All of it (the game server and its framework, the launcher, the
game client runtime, the portal, these docs and romevi.net) is under the **GNU General Public
License, version 3 or (at your option) any later version** (GPL). You may run it, study it,
change it and share it, with or without changes, under the terms of the GPL.

The code and data ROME VI took from other projects keep their own licenses and notices: some of
it was already under the GPL, some is under permissive licenses such as MIT, which the GPL
allows. [Credits](credits.md) names every one of them.

## The source code

The source code is public, in six repositories:

| Repository | What it is |
| --- | --- |
| [romevi-server](https://github.com/bardaexe/romevi-server) | The game server, the in-game framework, the scripting runtime and API, the examples and the editor extension |
| [romevi-client](https://github.com/bardaexe/romevi-client) | The launcher |
| [romevi-client-artifacts](https://github.com/bardaexe/romevi-client-artifacts) | The game client runtime, the program that runs the game |
| [romevi-portal](https://github.com/bardaexe/romevi-portal) | The portal: accounts, servers, downloads and its API |
| [romevi-docs](https://github.com/bardaexe/romevi-docs) | This documentation site |
| [romevi-landing](https://github.com/bardaexe/romevi-landing) | romevi.net |

The complete source of every published build is at the tag of that build: the launcher at the
tag of its version, the game client and the server at the tag of their build. The game client
package names both source commits it was built from in `SOURCE.txt`, beside the programs. If a
source link does not work for a build you got from ROME VI, ask ROME VI support and you get the
source at no charge.

Every package carries the GPL in its `LICENSE` file, the credits and notices in `NOTICE.md`, and
the list of the libraries it is built with, and their license texts, in `THIRD-PARTY-LICENSES`
(in the launcher: **Settings › About › Licenses**).

## Your resources and your server

- **Your resources are yours.** Scripts, pages and other resources you write for ROME VI are
  your own work, and ROME VI does not claim them: writing a resource against the scripting API
  and running it on a ROME VI server does not, in ROME VI's view, put it under the GPL. License
  your resources as you like.
- **Copying from ROME VI.** The examples, the scripting API definitions and the code examples in
  these docs are part of ROME VI and under the GPL too. Calling the API from your scripts needs
  no permission; if you copy a substantial piece of ROME VI's own code into a resource you
  publish, that piece stays under the GPL.
- **Natives.** The native names and signatures come from community research (credited on every
  native page). ROME VI's native table is under the GPL, with that credit kept.
- **Running a server**, and charging for what you make, is allowed as the portal's terms allow.

## What the GPL does not cover

The names **"ROME VI"** and **"Rage Online Modding Engine VI"**, and the ROME VI logos, icons
and other brand artwork, are not licensed under the GPL: they stay ROME VI's. You may share
unchanged copies of ROME VI with them. A changed version or a fork must use another name and
other artwork and must not present itself as ROME VI or as official, but it may say truthfully
what it is based on, such as "a fork of ROME VI". Every package explains this in its
`TRADEMARKS.md`.

The portal's server list and sign-in are services, not software you receive: the portal's terms
decide which builds they accept.

ROME VI is not affiliated with or endorsed by Rockstar Games or Take-Two Interactive. You need
your own copy of the game; game names, pictures and marks belong to their owners and are not
covered by any ROME VI license.
