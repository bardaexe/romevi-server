---
title: Licenses
description: What each part of ROME VI is licensed under, what you may do with your own resources and with the code examples, and where the source of each build is.
audience: players
order: 10
section: About ROME VI
---

# Licenses

ROME VI is made of several programs. Its own code is **source-available** under the ROME VI
Source-Available License: you can read it, but it is not open source. The parts that come from
free software stay free software under the GNU General Public License (GPL), version 3 or later.

## What each part is licensed under

| Part | License |
| --- | --- |
| The game client runtime (the program that runs the game) | GPL. It is a changed version of VODKA |
| The launcher | Mostly GPL: it grew from VILauncher and Mandyhub. Its online features (accounts, friends, servers, downloads) are under the ROME VI Source-Available License |
| The game server and its framework | The ROME VI Source-Available License, except the parts below |
| The key-prompt code of the framework, the game's own UI it shows for server resources, its code for other players' bodies, and its voice's speech chain (noise suppression, levelling, the open microphone) | GPL: they come from VODKA, larp and Darner, and from SixM and FasterMP |
| The framework's code for cars' controls | GPL: it comes from FasterMP and GotTwoApples |
| The framework's code that dresses players' characters | GPL: it comes from SixM, and from ExtendedShops for styles of the other body and of the city's people |
| The character screen built into the server | GNU Lesser General Public License (LGPL), version 3 or later: it is XEL's character creator, by Xeltax. Its list of every style of the game is GPL: it comes from ExtendedShops, by iMex6K |
| The script examples, the scripting API definitions, the editor extension, and the code examples in these docs | MIT License |
| The native reference data and the native pages | Creative Commons Attribution 4.0 (CC BY 4.0) |
| The portal, romevi.net, these docs and the community bot | The ROME VI Source-Available License |

Every package carries the exact list in its `LICENSE` file, with the full license texts in its
`LICENSES` folder.

## Your resources and your server

- **Your resources are yours.** Scripts, pages and other resources you write for ROME VI are not
  covered by any ROME VI license. License them as you like.
- **Copy the examples freely.** The code examples in these docs, the example resources and the
  scripting API definitions are under the MIT License, so you can paste them into your own
  resources, whatever license those have.
- **Natives.** The native names and signatures come from community research under CC BY 4.0:
  if you publish the data itself (not just call natives from your scripts), keep the credit
  below.
- **Running a server**, and charging for what you make, is allowed as the portal's terms allow.

## Where the source is

For every build that contains GPL code, its complete source is published at no charge: the
launcher at the tag of its version, the game client at the tag of its build. The game client
package names both source commits it was built from in `SOURCE.txt`, beside the programs. The
portal's [Licenses page](https://portal.romevi.net/licenses) says where to get them. If a
source link does not work for a build you got from ROME VI, ask ROME VI support and you get it
at no charge.

You may share and change the GPL parts under the GPL. A changed build must not use the
ROME VI name or logos and must say it is changed; the portal's server list and sign-in accept
official builds only.

## Credits

ROME VI is built on the work of many people: VODKA, larp, Darner, SixM, FasterMP and GotTwoApples for the framework's
game code, XEL and ExtendedShops for the character screen, VILauncher, Mandyhub, XSEmu and Ignition for the launcher, AutumnSoftwares for the
first version of the server, the ScriptHook VI NativeDB for the native data, and more.
[Credits](credits.md) names them all, with what ROME VI uses of theirs and its license.

Every program also carries the list of the libraries it is built with, and their license
texts, in `THIRD-PARTY-LICENSES`: beside the programs in the server and game client packages,
and in the launcher under **Settings › About › Licenses**.

## Names and pictures

"ROME VI" and its logos are not licensed by any of these licenses. ROME VI is not affiliated
with or endorsed by Rockstar Games or Take-Two Interactive; game names, pictures and marks
belong to their owners.
