# What the in-game client takes from others

`romevi-client` is ROME VI's own code (GPL-3.0). What it takes from other projects, and under
which licence:

| Source | What is taken from it | Licence |
|---|---|---|
| **VODKA** (by skuza, a fork of larp), `external/vodka`, v0.7.3: `crates/larp-formats/src/gfx.rs`, `abc.rs`; `crates/larp-game/src/prompts.rs`, `prompts/playstation.rs`, `prompts/font.rs`, `prompts/hook.rs` | The key prompts: reading and writing the icon movie and its ActionScript classes (`romevi-prompts/src/formats/`), reading its icons and drawing them as key caps (`romevi-prompts/src/icons.rs`), the PlayStation symbols (`romevi-prompts/src/playstation.rs`), the way the live icon classes are compiled (`romevi-prompts/src/live.rs`), the glyph outlines from the host's fonts (`src/prompts/font.rs`), and the two title hooks (`romevi-game/src/prompts.rs`, with `romevi-game/src/callhook.rs` from the same source). Changed and extended as each file's header says | **GPL-3.0-or-later** |
| **Darner** (tyr0nsur/Darner), `crates/darner-game/src/prompts/font.rs`, as VODKA took it | The glyph outlines from the host's fonts (`src/prompts/font.rs`) | **GPL-3.0-or-later** |
| **SixM** (github.com/traidy2222/sixm), `external/sixm` at `ad3eeab`: `mods/sixm/src/game_notice.rs`, `game_prompt.rs`, `game_interaction.rs`, `list_menu.rs` | The game's own UI for server resources: the check of a function's first bytes (`romevi-game/src/ui/code.rs`), the HUD notices (`romevi-game/src/ui/notice.rs`), the button prompt's words (`romevi-game/src/ui/prompt.rs`), the world interaction's words (`romevi-game/src/ui/interaction.rs`) and the list menu's lent labels (`romevi-game/src/ui/list_menu.rs`), with the natives' recipes in `src/ui/`. Changed and extended as each file's header says | **GPL-3.0** |
| **VISE** (github.com/letilav0/VISE), as SixM carries it | The addresses, record layouts and recipes behind the four SixM files above | **MIT**, Copyright (c) 2026 letilav0 |
| **vise-skate** (github.com/xdyujx/vise-skate), as SixM carries it | The list menu's natives' arguments and the labels it lends | **MIT**, Copyright (c) 2026 xdyujx |
| **Sprint Indoors & Hotel Fast Travel** 1.0.1 (https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel), commit `1d099796776ebc1cddef37b61b0f158ef2929b5b` | The ids of the two ped config flags for sprinting indoors and running in shops, and checking them four times a second (`src/indoors.rs`). No code: what is taken is written anew in Rust | **MIT**, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors |

VODKA and Darner are GPL-3.0-or-later and SixM is GPL-3.0, as ROME VI is (GPL-3.0): their code
is used under the same licence, and each file taken from them names its source at its top.

The working copy of Sprint Indoors & Hotel Fast Travel that was studied had no `LICENSE` file; the text below is the one in its
commit (`git show 1d09979:LICENSE`), which its README points to.

MIT code in a GPL-3.0 work is allowed with its notice kept, which this file and the header of
`src/indoors.rs` do:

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

The MIT notices of VISE and vise-skate, as SixM carries them (`mods/sixm/VISE-LICENSE`,
`mods/sixm/VISE-SKATE-LICENSE`); the headers of `romevi-game/src/ui/` name both:

VISE:

> MIT License
>
> Copyright (c) 2026 letilav0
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

vise-skate:

> MIT License
>
> Copyright (c) 2026 xdyujx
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
