# What the in-game client takes from others

`romevi-client` is ROME VI's own code (GPL-3.0). What it takes from other projects, and under
which licence:

| Source | What is taken from it | Licence |
|---|---|---|
| **VODKA** (by skuza, a fork of larp), `external/vodka`, v0.7.3: `crates/larp-formats/src/gfx.rs`, `abc.rs`; `crates/larp-game/src/prompts.rs`, `prompts/playstation.rs`, `prompts/font.rs`, `prompts/hook.rs` | The key prompts: reading and writing the icon movie and its ActionScript classes (`romevi-prompts/src/formats/`), reading its icons and drawing them as key caps (`romevi-prompts/src/icons.rs`), the PlayStation symbols (`romevi-prompts/src/playstation.rs`), the way the live icon classes are compiled (`romevi-prompts/src/live.rs`), the glyph outlines from the host's fonts (`src/prompts/font.rs`), and the two title hooks (`romevi-game/src/prompts.rs`, with `romevi-game/src/callhook.rs` from the same source). Changed and extended as each file's header says | **GPL-3.0-or-later** |
| **Darner** (tyr0nsur/Darner), `crates/darner-game/src/prompts/font.rs`, as VODKA took it | The glyph outlines from the host's fonts (`src/prompts/font.rs`) | **GPL-3.0-or-later** |
| **Sprint Indoors & Hotel Fast Travel** 1.0.1 (https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel), commit `1d099796776ebc1cddef37b61b0f158ef2929b5b` | The ids of the two ped config flags for sprinting indoors and running in shops, and checking them four times a second (`src/indoors.rs`). No code: what is taken is written anew in Rust | **MIT**, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors |

VODKA and Darner are GPL-3.0-or-later, as ROME VI is (GPL-3.0): their code is used under the
same licence, and each file taken from them names its source at its top.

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
