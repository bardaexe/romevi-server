---
title: Licenses and credits
description: What each part of ROME VI is licensed under, what you may do with your own resources and with the code examples, where the source of each build is, and whose work ROME VI is built on.
audience: players
order: 10
section: About ROME VI
---

# Licenses and credits

ROME VI is made of several programs. Its own code is **source-available** under the ROME VI
Source-Available License: you can read it, but it is not open source. The parts that come from
free software stay free software under the GNU General Public License (GPL), version 3 or later.

## What each part is licensed under

| Part | License |
| --- | --- |
| The game client runtime (the program that runs the game) | GPL. It is a changed version of VODKA |
| The launcher | Mostly GPL: it grew from VILauncher and Mandyhub. Its online features (accounts, friends, servers, downloads) are under the ROME VI Source-Available License |
| The game server and its framework | The ROME VI Source-Available License, except the parts below |
| The key-prompt code of the framework | GPL: it comes from VODKA, larp and Darner |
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

| Who | What | License |
| --- | --- | --- |
| VODKA, by skuza and contributors, a fork of larp | The game client runtime, and the key-prompt code | GPL |
| larp, and Darner by tyr0nsur (TrustNo1) and contributors | Parts of the key-prompt code, by way of VODKA | GPL |
| VILauncher by the VIPortLive team, and Mandyhub by Zettrox and the Mandyhub contributors | The launcher ROME VI's launcher grew from | GPL |
| AutumnSoftwares | The first version of the server, the session protocol, the script runtime and the voice code. It was replaced in December 2026 by code written anew; builds published before then held it and stay GPL for those versions | GPL (earlier builds only) |
| vicehook, by Ethan Aldrich | The layouts of the object and weapon requests, and the weapon list | MIT |
| Sprint Indoors & Hotel Fast Travel contributors | The flags for sprinting indoors and running in shops | MIT |
| ScriptHook VI contributors | The native reference data: "NativeDB for Xbox build 1.0.2.1, ScriptHook VI contributors", reduced to the columns ROME VI uses, with names added from VISE and gta6-hash-database | CC BY 4.0 |
| VISE by letilav0, and gta6-hash-database by NotHGM | More native names | MIT |
| Servo and mozjs | In-game pages, unchanged; source at the Servo project, tag v0.9.0 | Mozilla Public License 2.0 |
| GStreamer | Video and sound in in-game pages, as separate libraries | LGPL 2.1 or later |
| Lua 5.4, by Lua.org, PUC-Rio | The script engine | MIT |
| Inter, Schibsted Grotesk, Yellowtail | The fonts | SIL Open Font License 1.1; Apache License 2.0 |

Every program also carries the list of the libraries it is built with, and their license
texts, in `THIRD-PARTY-LICENSES`: beside the programs in the server and game client packages,
and in the launcher under **Settings › About › Licenses**.

## Names and pictures

"ROME VI" and its logos are not licensed by any of these licenses. ROME VI is not affiliated
with or endorsed by Rockstar Games or Take-Two Interactive; game names, pictures and marks
belong to their owners.
