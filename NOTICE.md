# ROME VI server and framework: credits and notices

Copyright (c) 2026 ROME VI and the ROME VI contributors.

ROME VI (Rage Online Modding Engine VI) is free software under the GNU General Public License,
version 3 or later (`LICENSE`). It is built on the work of many other people. This file names
them, says what of theirs is in ROME VI and where, and keeps the notices their licenses ask for.
It is shipped inside every package made from this repository (the server, and the framework in
the game client's package).

ROME VI is not affiliated with, approved or endorsed by the publisher of the game it works with.
All game names and marks belong to their owners.

## Credits

### Code

| Project and authors | What ROME VI uses, and where | License |
|---|---|---|
| **AutumnSoftwares** | Wrote the first version of this repository, from 5 to 7 December 2026 (its first 29 commits, when the crates were named `darner-*`): the first server, the session protocol, the script runtime and the voice crate. ROME VI grew from that start; those parts were later written again | GPL-3.0-or-later |
| **VODKA** by skuza and contributors, https://github.com/skuza-oss/vodka | Version 0.7.3: reading and writing the key-prompt icon movie and its ActionScript classes (`crates/romevi-prompts/src/formats/`), reading its icons and drawing them as key caps (`crates/romevi-prompts/src/icons.rs`), the PlayStation symbols (`crates/romevi-prompts/src/playstation.rs`), how the live icon classes are compiled (`crates/romevi-prompts/src/live.rs`), the glyph outlines from the host's fonts (`crates/romevi-client/src/prompts/font.rs`) and the two title hooks (`crates/romevi-game/src/prompts.rs`). Changed and extended as each file's header says | GPL-3.0-or-later |
| **larp** and its contributors (the CNF build, https://github.com/roystonfernz21/CNF-larp-GTA-6, and upstream https://github.com/larpcity/larp), as VODKA carries it | The call-hook thunks, byte for byte (`crates/romevi-game/src/callhook.rs`, from `crates/larp-loader/src/callhook.rs`) | GPL-3.0-or-later |
| **Darner** by tyr0nsur (TrustNo1) and contributors, https://git.gtahub.st/TrustNo1/Darner | The glyph outlines and the prompt hooks (`crates/darner-game/src/prompts/font.rs`), by way of VODKA → `crates/romevi-client/src/prompts/font.rs` | GPL-3.0-or-later |
| **SixM** by traidy2222, https://github.com/traidy2222/sixm | Commit `ad3eeab`, `mods/sixm/src/game_notice.rs`, `game_prompt.rs`, `game_interaction.rs`, `list_menu.rs`: the game's own UI for server resources, namely the check of a function's first bytes, the HUD notices, the words of a button prompt and of a world interaction, and the list menu's lent labels (`crates/romevi-game/src/ui/`), and the natives' recipes for prompts, interactions and the list menu (`crates/romevi-client/src/ui/mod.rs`). Changed and extended as each file's header says | GPL-3.0-or-later |
| **VISE** by letilav0, https://github.com/letilav0/VISE | As SixM carries it: the addresses, record layouts and recipes behind the SixM files above (`crates/romevi-game/src/ui/`). Also native names (see Data) | MIT, Copyright (c) 2026 letilav0 |
| **vise-skate** by xdyujx, https://github.com/xdyujx/vise-skate | As SixM carries it: the list menu's natives' arguments and the labels it lends (`crates/romevi-game/src/ui/list_menu.rs`) | MIT, Copyright (c) 2026 xdyujx |
| **vicehook** (ViceHook) by Ethan Aldrich, https://github.com/0x000NULL/vicehook | The layouts of the object and weapon requests (`VI_CREATE_OBJECT_ASYNC`, giving a weapon) → `crates/romevi-game/src/spawn.rs`; the weapon list and its classes → `crates/romevi-server/src/fights/weapons.rs`. Its research on making objects and giving weapons in the game is also what the framework's spawning is built on | MIT, Copyright (c) 2026 Ethan Aldrich |
| **Sprint Indoors & Hotel Fast Travel** by Derksniff and contributors, https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel | Version 1.0.1, commit `1d099796776ebc1cddef37b61b0f158ef2929b5b`: the ids of the two ped config flags for sprinting indoors and running in shops, and checking them four times a second → `crates/romevi-client/src/indoors.rs`. No code: what is taken is written anew in Rust | MIT, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors |

### Data

| Source and authors | What ROME VI uses | License |
|---|---|---|
| **ScriptHook VI NativeDB** by the ScriptHook VI contributors, https://github.com/modpapi/scripthook-vi | The native table (`crates/romevi-session/data/natives.tsv`) and everything made from it: ids, handler offsets, namespaces, names, parameters and results. Credit: "NativeDB for Xbox build 1.0.2.1, ScriptHook VI contributors" | CC BY 4.0 |
| **VISE** by letilav0, with names it gathered from ragetools/vi-natives and from reditec's SparkIV and OpenRage | Names for natives the primary table leaves unnamed, aliases, namespaces | MIT, Copyright (c) 2026 letilav0 |
| **gta6-hash-database** by NotHGM, https://github.com/NotHGM/gta6-hash-database, with rows from **openrage** (OpenRage contributors) and **GTAVI-Native-Database** (RAGEngineer and contributors) | More aliases | MIT |

### Libraries

| Library | What for | License |
|---|---|---|
| **Servo** and **mozjs** (SpiderMonkey), https://github.com/servo/servo | The in-game pages (`romevi-nui.exe`) | MPL-2.0 |
| **GStreamer** and **GLib**, https://gstreamer.freedesktop.org | Video and sound in in-game pages, as separate libraries | LGPL-2.1-or-later |
| **Lua** 5.4 by Lua.org, PUC-Rio | The script engine | MIT |
| quinn, rustls, aws-lc-rs, ring, mlua, redb, opus and about 880 other Rust packages | Everything else; each program lists them in its `THIRD-PARTY-LICENSES` | MIT, Apache-2.0, ISC, BSD, Zlib and others |

And the ROME VI contributors: see the commit history.

## License of this repository

All of ROME VI's own code, documentation and data in this repository is under the **GNU General
Public License, version 3 or later** (`LICENSE`, also in `LICENSES/GPL-3.0-or-later.txt`),
including the script examples, the script API definitions, `crates/romevi-abi/`, `docs/api/`,
the editor extension (`tools/vscode/`), the native table and the native pages. Each source file
names its license in its first lines (`SPDX-License-Identifier`); `python
scripts/check-licenses.py` checks them.

Code and data taken from others keep their authors' notices, kept in the files' headers and in
this file:

- the GPL-3.0-or-later code of VODKA, larp, Darner and SixM stays under that license, as the
  whole repository now is;
- the MIT parts (VISE, vise-skate, vicehook, Sprint Indoors & Hotel Fast Travel, the native
  names) keep their copyright lines and the MIT notice below, which the GPL allows;
- the native table is an adaptation of the CC BY 4.0 NativeDB. ROME VI's adaptation is under
  GPL-3.0-or-later, as CC BY 4.0 section 3(b) allows; the credit above and the note of what was
  changed stay with it.

The names "ROME VI" and "Rage Online Modding Engine VI" and the ROME VI logos are not covered by
the GPL: see `TRADEMARKS.md`.

In the programs built from this repository, every program is under GPL-3.0-or-later and ships
with this file, `LICENSE`, `TRADEMARKS.md` and its `THIRD-PARTY-LICENSES`. The complete source
of every published build is in this repository at the tag of that build
(https://github.com/bardaexe/romevi-server).

## The native table in detail

`crates/romevi-session/data/natives.tsv` and the pages in `docs/natives/` are generated by
`tools/natives/generate.py`. They describe the script natives of one game build (Xbox 1.0.2.1,
PE timestamp 1794606036): each native's 64-bit id, the offset of its handler, its namespace, its
name, its parameters and what it returns. The table holds facts about the game and names people
gave them; no code of the game or of these projects is in it.

| Source | What is used | License and required credit |
|---|---|---|
| A reviewed snapshot (`assets/natives/1794606036.json`, `reviewed-natives.jsonl`, commit `cd054535c08ee2d7b0e4aa23a2e29fe15b15590e`) of the **ScriptHook VI NativeDB** (https://github.com/modpapi/scripthook-vi, `nativedb/db/1794606036`, base revision `57b1946d1a72ef055766ac76f2145151ee53feb6`) by the ScriptHook VI contributors | Every row: id, handler offset, namespace, name and how sure it is, parameter names and types, return type, the two natives that must never be called, earlier spellings | **CC BY 4.0** for the database (`nativedb/db/LICENSE` upstream; the rest of ScriptHook VI is GPL-3.0 and none of it is used). Credit: "NativeDB for Xbox build 1.0.2.1, ScriptHook VI contributors". Changes: reduced to the columns above; names added from the sources below |
| **VISE** (https://github.com/letilav0/VISE, `profiles/natives.1.0.2.1.json`), commit `a716530e7ac37ef10776395b097c81eda71c8b51`. Its names come from ragetools/vi-natives and reditec's SparkIV and OpenRage | A name for natives the primary table leaves unnamed (4,712), other names as aliases (314), a namespace where none was known. Its handler offsets were only compared (all 6,829 agree) | **MIT**, Copyright (c) 2026 letilav0 |
| **gta6-hash-database** (https://github.com/NotHGM/gta6-hash-database, `data/natives/natives.tsv`), commit `66a512b7943ac226c3d1a6764b65f2f2eeac1410` | More aliases (156), only from rows whose name its file attributes to openrage or RAGEngineer/GTAVI-Native-Database | **MIT** (the repository, Copyright (c) 2026 NotHGM; openrage, Copyright (c) 2026 OpenRage contributors; GTAVI-Native-Database, Copyright (c) 2026 RAGEngineer & Contributors) |

Not taken, and why:

- **OnlyMoisties/gta6-native-db**, which gta6-hash-database carries in its `ps5_handler`,
  `params` and `return` columns: published without a license, and for the PS5 build. Those
  columns are never read.
- **ScriptHook VI's code, headers and generated bindings** (GPL-3.0): not needed; only the
  CC BY 4.0 database. Its newer revisions of the database were not merged: regenerate from a
  newer snapshot to take them.
- **VISE's deeper research files** (`docs/re-deep/discovered-unnamed-natives*.json`, the open
  pull requests): proposals not yet in its profile.
- A name another native already answers to (48 across the two secondary sources) is left out
  rather than guessed at.

How to make the table again is in `tools/natives/NOTICE.md`.

## Libraries in detail

Built into the programs of this repository. The full list with every license text is in the
`THIRD-PARTY-LICENSES` file shipped with each program (generated at build time from
`Cargo.lock` by `cargo about`, `about.toml`).

| Library | License | Note |
|---|---|---|
| **Servo** 0.9.0 and **mozjs** 0.28.0 (SpiderMonkey, `mozjs_sys` 153.8.0) | MPL-2.0 (and the licenses of their own dependencies) | Built into `romevi-nui.exe`, the page host, unchanged. Their source is at https://github.com/servo/servo (tag `v0.9.0`) and https://github.com/servo/mozjs, and in the crates of those versions on crates.io. No Servo or mozjs file is changed; if one ever is, that file is published with the build |
| **GStreamer** 1.x and its plugins, **GLib** and the libraries they build on | LGPL-2.1-or-later (GStreamer, GLib); each other library under its own license | Shipped as separate, unmodified DLLs beside `romevi-nui.exe` that can be replaced. Their license texts are shipped in `licenses/gstreamer/` beside them; their source is at https://gstreamer.freedesktop.org/src/ and https://gitlab.freedesktop.org/gstreamer/cerbero |
| **Lua** 5.4.8 (through `mlua` and `lua-src`, built from source) | MIT, Copyright (c) 1994-2025 Lua.org, PUC-Rio | In the server and `romevi-lua.dll` |
| quinn, rustls, aws-lc-rs, ring and about 880 other Rust packages | MIT, Apache-2.0, ISC, BSD-2-Clause, BSD-3-Clause, Zlib, Unicode-3.0, CDLA-Permissive-2.0 and others | `THIRD-PARTY-LICENSES` |
| The editor extension (`tools/vscode`): its npm build tools | MIT mostly; `jszip` is taken under MIT (it offers "MIT OR GPL-3.0-or-later") | Not shipped in a program of this repository |

## License texts

The texts of the licenses named here are in `LICENSES/`. The notices below are the ones the code
and data taken from other projects require to be kept.

The working copy of Sprint Indoors & Hotel Fast Travel that was studied had no `LICENSE` file;
the text below is the one in its commit (`git show 1d09979:LICENSE`), which its README points
to.

### MIT: Sprint Indoors & Hotel Fast Travel

> MIT License
>
> Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: vicehook

> MIT License
>
> Copyright (c) 2026 Ethan Aldrich
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: VISE, vise-skate, gta6-hash-database, openrage, GTAVI-Native-Database

For VISE (Copyright (c) 2026 letilav0), vise-skate (Copyright (c) 2026 xdyujx),
gta6-hash-database (Copyright (c) 2026 NotHGM), openrage (Copyright (c) 2026 OpenRage
contributors) and GTAVI-Native-Database (Copyright (c) 2026 RAGEngineer & Contributors):

> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### MIT: Lua

> Copyright (c) 1994-2025 Lua.org, PUC-Rio.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in
> all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
> THE SOFTWARE.

### MPL-2.0: Servo and mozjs

Servo and mozjs are subject to the terms of the Mozilla Public License, v. 2.0. A copy of that
license is at https://mozilla.org/MPL/2.0/ and in the `THIRD-PARTY-LICENSES` file of
`romevi-nui.exe`. The source code of the versions used is available as stated above.

### CC BY 4.0: ScriptHook VI NativeDB

"NativeDB for Xbox build 1.0.2.1, ScriptHook VI contributors", licensed under the Creative
Commons Attribution 4.0 International License (`LICENSES/CC-BY-4.0.txt`,
https://creativecommons.org/licenses/by/4.0/). Changed: reduced to the columns listed above,
with names added from VISE and gta6-hash-database. ROME VI's changed table is under
GPL-3.0-or-later.
