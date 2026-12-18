---
title: Credits
description: Every project and person whose code, data or research is in ROME VI, what of theirs ROME VI uses, and under which license.
audience: players
order: 11
section: About ROME VI
---

# Credits

ROME VI stands on the work of many people. This page names everyone whose code, data or
research is in ROME VI, what it does there, and the license it came under. Thank you all.
Every package also carries these credits, with the license notices they need, in its
`NOTICE.md`, and the launcher shows them under **Settings › About › Licenses**. Which part of
ROME VI is under which license is on [Licenses](licenses.md).

## The game server and its framework

| Who | What ROME VI uses | License |
| --- | --- | --- |
| **AutumnSoftwares** | Wrote the first version of the ROME VI server (5 to 7 December 2026): the server, the session protocol, the script runtime and the voice code. ROME VI grew from that start. That code was replaced in December 2026 by code written anew; builds published before then held it and stay under the GPL for those versions | GPL 3.0 or later (earlier builds) |
| [VODKA](https://github.com/skuza-oss/vodka), by skuza and contributors | The key prompts: the icon movie, the key caps, the PlayStation symbols, the glyph outlines and the title hooks | GPL 3.0 or later |
| larp and its contributors | The call-hook thunks, by way of VODKA | GPL 3.0 or later |
| [Darner](https://git.gtahub.st/TrustNo1/Darner), by tyr0nsur (TrustNo1) and contributors | The glyph outlines and the prompt hooks, by way of VODKA | GPL 3.0 or later |
| [SixM](https://github.com/traidy2222/sixm), by traidy2222 | The game's own UI for server resources: HUD notices, button prompts, world interactions and the list menu | GPL 3.0 or later |
| [FasterMP](https://github.com/traidy2222/FasterMP) (formerly SixM), by traidy2222 and contributors | Other players' bodies as their games drew them: reading a body's skeleton and the clips it plays, and the hooks that show them on other players | GPL 3.0 or later |
| [VISE](https://github.com/letilav0/VISE), by letilav0 | The addresses and recipes behind that UI, by way of SixM, and native names | MIT |
| [FasterMP](https://github.com/traidy2222/FasterMP) (formerly SixM), by traidy2222 and contributors | Reading and writing a car's controls | GPL 3.0 or later |
| [FasterMP](https://github.com/traidy2222/FasterMP) (formerly SixM), by traidy2222 and contributors | The voice's speech chain: noise suppression, levelling quiet voices, rolling off loud peaks, and the open microphone's speech gate | GPL 3.0 or later |
| [GotTwoApples](https://github.com/TideOPL/GotTwoApples), by TideOPL | Where a car's controls are in the game and how they are written, by way of FasterMP | GPL 3.0 or later |
| [vise-skate](https://github.com/xdyujx/vise-skate), by xdyujx | The list menu's arguments and labels, by way of SixM | MIT |
| [KeepMyHUD](https://github.com/neocromicon/KeepMyHUD), by neocromicon | Where the HUD keeps the cash, the bank and the stamina and focus bars, which a server can take off the HUD | MIT |
| [vicehook](https://github.com/0x000NULL/vicehook), by Ethan Aldrich | The layouts of the object and weapon requests, and the weapon list | MIT |
| [Sprint Indoors & Hotel Fast Travel](https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel), by Derksniff and contributors | The flags for sprinting indoors and running in shops | MIT |
| ScriptHook VI contributors | The native reference data: "NativeDB for Xbox build 1.0.2.1, ScriptHook VI contributors", reduced to the columns ROME VI uses, with names added from VISE and gta6-hash-database | CC BY 4.0 |
| [gta6-hash-database](https://github.com/NotHGM/gta6-hash-database), by NotHGM, with names from openrage (OpenRage contributors) and GTAVI-Native-Database (RAGEngineer and contributors); ragetools/vi-natives and reditec's SparkIV and OpenRage, by way of VISE | More native names | MIT |
| [Servo](https://github.com/servo/servo) and mozjs | The in-game pages, unchanged | Mozilla Public License 2.0 |
| [GStreamer](https://gstreamer.freedesktop.org) | Video and sound in in-game pages, as separate libraries | LGPL 2.1 or later |
| Lua 5.4, by Lua.org, PUC-Rio | The script engine | MIT |
| [XEL](https://github.com/xel-framework/xel), by Xeltax | The character screen: its page, its catalogue of faces, hair and clothes, and the pictures of them | LGPL 3.0 or later |
| [SixM](https://github.com/traidy2222/sixm), by traidy2222 | How the game puts clothes on a person and takes them off, and the queue that paces it | GPL 3.0 or later |
| [GotTwoApples](https://github.com/TideOPL/GotTwoApples), by TideOPL | Parts of that clothes code, by way of SixM | GPL 3.0 or later |
| [ExtendedShops](https://github.com/iMex6K/ExtendedShops), by iMex6K | Every style on every body in the character screen: the list of the game's styles, how a street person's styles are brought in, and fitting a style to the other body | GPL 3.0 |
| [Kerosene](https://github.com/ACDevkit/Kerosene), by ACDevkit and contributors | Where the game keeps a piece's kind and how it takes clothes off, by way of SixM; the keys of the two body models, by way of XEL | MIT |
| [Barlow](https://github.com/jpt/barlow), by The Barlow Project Authors | The character screen's font, Barlow Condensed | SIL Open Font License 1.1 |

## The launcher

| Who | What ROME VI uses | License |
| --- | --- | --- |
| [VILauncher](https://github.com/dazacode/vilauncher), by the VIPortLive team (dazacode and contributors) | The launcher ROME VI's launcher began as a fork of | GPL 3.0 or later |
| [Mandyhub](https://github.com/TheGameOnAddict/mandyhub-sinkfinger), by Zettrox and the Mandyhub contributors | VILauncher's own origin | GPL 3.0 or later |
| ellion369 (the redesign), Dolo22 (macOS), karrot0 (Linux), TheGameOnAddict (save picker, checkpoints, presets, build tracking), ySKELLETONX / GUILHERME THEILACKER (Brazilian Portuguese, renamed-program detection), akosd127 (Hungarian), neocromicon (what's new), Matartos (changes tab, save protection), donpolloasd (PS4 and PS5 controllers), GTA SIX Whispers (safety feedback) | Their work in VILauncher and Mandyhub | GPL 3.0 or later |
| Louisreed, Sym3d, Danial Shirali, Elliot, arno721, 0xSAW, Maxim Mudryi, ShyVortex, all3n1k, yasserxb | Their commits in the launcher's history | GPL 3.0 or later |
| [XSEmu](https://github.com/zortos293/XSEmu), by zortos293 | Version picking and runner updates, progress parsing, save transfer, hardware details, the window and the in-game bar, and the launch profiles | GPL 3.0 or later |
| [Ignition](https://github.com/femurfracture/Ignition), by femurfracture | The game settings editor, launch options, ReShade looks, the quit hotkey and save transfer | MIT |
| larp and its contributors | The runtime's environment variables the launch profiles set, from larp's own documentation | GPL 3.0 or later |
| [Dashboard Icons](https://github.com/homarr-labs/dashboard-icons), by homarr-labs | The vector of the game's logo on the library page (the logo itself belongs to its owner) | Apache 2.0 |
| Tauri, React and about 750 other libraries | The launcher's window and everything under it | MIT, Apache 2.0 and others |

## The game client runtime

The runtime is a changed version of VODKA. With it come the projects whose code VODKA took,
and a few ROME VI took itself.

| Who | What ROME VI uses | License |
| --- | --- | --- |
| [VODKA](https://github.com/skuza-oss/vodka), by skuza and contributors | The whole runtime | GPL 3.0 or later |
| larp (CNF build) and its contributors | VODKA's base | GPL 3.0 or later |
| Upstream larp (LarpCity) contributors | Dozens of CPU, GPU, ray tracing, shader and correctness improvements, the mods folder, haptics and more | GPL 3.0 or later |
| VIctory, by Marvisak and contributors | The original compatibility layer | GPL 3.0 or later |
| [Darner](https://git.gtahub.st/TrustNo1/Darner), by TrustNo1 and contributors, with effects from VIda and [ZiZc3's VI-Patch](https://github.com/ZiZc3/VI-Patch) | Mouse and keyboard bindings, mouse look, map and menu hooks, the post-processing toggles, HDR, and the benchmark baseline | GPL 3.0 or later |
| Community Enhanced larp, by gamingwithhomie and contributors | Save recovery, decoding and GPU fixes, screen-effect toggles and more | GPL 3.0 or later |
| [VI-Ultrawide](https://github.com/outcome/VI-Ultrawide), by outcome (PicaroDL) | Ultrawide and any-resolution support with a scaled HUD | MIT |
| OceanDrive, by SpaYco and contributors | Pipeline compilation, diagnostics, an upscaler fallback, the NVIDIA shader-heap setup | GPL 3.0 |
| GIMZZY | The audio crackling fixes, memory and hitch fixes, GPU and shader passes | GPL 3.0 or later |
| DropItLikeItsHot (RicerBoy), MiniXS (Androtim), Boxon (CaullenOmdahl) | Texture levels, descriptor fixes, memory watching and frame pacing, culling first | GPL 3.0 or later |
| [larp-weather-fix](https://github.com/sov87/larp-weather-fix), by sov87 | The weather fix | GPL 3.0 or later |
| SAS CNF LARP LAUNCHER, by SASKOMANDO | A hook fix, by way of upstream larp | GPL 3.0 |
| jaxe, by MrEikka | XeSS frame generation | GPL 3.0 |
| [Universal MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker), by dashdogy | DLSS frame generation on more graphics cards, downloaded on demand | MIT |
| D3D12 Memory Allocator (AMD), libdeflate (Eric Biggers and Google), Opus (Xiph.Org and others) | Built into the runtime | MIT, MIT, BSD 3-Clause |
| Direct3D 12 Agility SDK, DLSS, Streamline, FidelityFX, XeSS, SDL3, dlssg_for_sm86 (sdli1995) | Downloaded at install, each with its own license beside it | Their vendors' terms |

## The websites

The portal, romevi.net and these docs are built with React, React Router, Vite, Tailwind CSS and
other libraries (MIT, ISC, Apache 2.0 and others), and use the fonts Inter and Schibsted
Grotesk (SIL Open Font License 1.1) and Yellowtail (Apache 2.0); the launcher also uses
Vazirmatn (SIL Open Font License 1.1). The game catalog in these docs takes its vehicle, weapon
and ped stats from [DurtyFree's GTA VI data dumps](https://github.com/DurtyFree/gta-vi-data-dumps),
and some vehicle names from gta6-hash-database (MIT).

## And

The ROME VI contributors, and everyone who tests, reports problems and helps in the community.
