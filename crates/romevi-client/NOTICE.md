# What the in-game client takes from others

`romevi-client` is ROME VI's own code (GPL-3.0). What it takes from other projects, and under
which licence:

| Source | What is taken from it | Licence |
|---|---|---|
| **Sprint Indoors & Hotel Fast Travel** 1.0.1 (https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel), commit `1d099796776ebc1cddef37b61b0f158ef2929b5b` | Its table of buildings, measured in the game on build 1.0.2.1: every spot's position and heading, which spot leads where, and the spots' names (`src/travel/places.rs`). The ids of the two ped config flags for sprinting indoors and running in shops, and checking them four times a second (`src/indoors.rs`). The fast travel timings (the fade, the hold while the floor loads, the camera behind the player) and the spot checks (2 m around a spot, 2.5 m up or down, facing within 1.22 rad) (`src/travel/`). No code: what is taken is written anew in Rust | **MIT**, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors |

The working copy that was studied had no `LICENSE` file; the text below is the one in its
commit (`git show 1d09979:LICENSE`), which its README points to.

MIT code in a GPL-3.0 work is allowed with its notice kept, which this file and the headers of
`src/travel/places.rs` and `src/indoors.rs` do:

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
