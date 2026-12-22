# Contributing to ROME VI

Thank you for helping. Please read this page before opening a pull request.

## Which license applies to your contribution

| Where you contribute | License of that part | Agreement needed |
|---|---|---|
| `crates/romevi-prompts/`, `crates/romevi-game/src/callhook.rs`, `crates/romevi-game/src/prompts.rs`, `crates/romevi-client/src/prompts/` (the key prompts), `crates/romevi-game/src/ui/`, `crates/romevi-client/src/gameui/mod.rs` (the game's own UI for server resources), `crates/romevi-game/src/phone/` (the game's phone), `crates/romevi-game/src/phone_model.rs` (the phone model the player takes out), `crates/romevi-game/src/guards/`, `crates/romevi-game/src/clock/` (the game's crash guards and the shared clock), `crates/romevi-game/src/outfit/`, `crates/romevi-client/src/game/dress.rs` (dressing a ped), `crates/romevi-game/src/pose/` (other players' bodies as their games drew them), `crates/romevi-game/src/vehicle_input/` (the cars' control component), `crates/romevi-client/src/voice/speech/` (the voice's speech chain) | GPL-3.0-or-later | Sign-off only (below). Your contribution is licensed under GPL-3.0-or-later, `crates/romevi-client/src/voice/speech/` (the voice's speech chain), `crates/romevi-game/src/roll/`, `crates/romevi-client/src/world/roll/` (the combat roll), `crates/romevi-game/src/shape/` (the players' build and size) | GPL-3.0-or-later | Sign-off only (below). Your contribution is licensed under GPL-3.0-or-later, like the rest of those paths |
| Examples, script API definitions, `crates/romevi-abi/`, `docs/api/`, the editor extension (`tools/vscode/`) | MIT | Sign-off **and** the contributor agreement (so that code can move between parts) |
| Native table and native pages (`crates/romevi-natives/data/natives.tsv`, `docs/natives/`) | CC BY 4.0 (generated: change the generator, not the table) | As the generator's part |
| Everything else | ROME VI Source-Available License | Sign-off **and** the contributor agreement |

The root `LICENSE` of this repository is the exact list. Each source file names its license
in its first lines.

## Rules for every contribution

1. **Your own work only.** Do not paste code from other projects, from decompiled programs,
   from leaked sources or from the game. If you bring in code from another project, say so in
   the pull request, name its license, put the source in the file's first lines and add a row
   to `NOTICE.md`.
2. **GPL code goes only into the GPL paths.** Code under the GNU General Public License (or
   any license that does not allow the ROME VI license) may be added only to the paths the
   root `LICENSE` lists under the GPL, never anywhere else. Do not move code out of a GPL path
   into another part.
3. **No game content.** No files, pictures, sounds or text from the game.
4. **No secrets.** No keys, tokens, passwords, server configuration or personal data, in
   code, tests, logs or screenshots.
5. **Keep notices.** Do not remove or change copyright, license or credit lines. A new source
   file starts with the copyright and `SPDX-License-Identifier` lines of its path
   (`python scripts/check-licenses.py --fix` adds them).
6. **No magic numbers.** A number whose meaning is not obvious gets a named constant with a
   short comment saying what it is (for game offsets and hashes, also where it comes from).
   Obvious numbers (0, 1, a clear index, a loop step) can stay.
7. **No cryptic short names.** Names say what the thing is. Do not bind a long path or value to
   a short name to save typing (not `D = rust.machine.defines`); imports are fine, cryptic
   aliases are not.
8. **AI-assisted code** is welcome if you have read it, understand it, and can make the
   promises in the agreement for it.
9. **Security problems** are reported privately, not in a public issue: through "Report a
   vulnerability" on the repository's Security tab, or the support page of the ROME VI portal.
10. **The checks pass** before review, the same ones CI runs (`.github/workflows/checks.yml`):
    `cargo fmt --all` (whole crates), `cargo clippy --workspace --all-targets --locked -- -D
    warnings`, `cargo test --workspace --locked`, `cargo run -p romevi-api --locked -- --check`,
    and `python scripts/check-licenses.py`, `check-layers.py`, `check-sizes.py` and
    `pins.py --check`.
11. **Code goes where the architecture puts it.** `docs/design/ARCHITECTURE.md` says which crate
    and folder each thing belongs in, which layers a module may use, how large files and
    functions may grow, and how to add a class, a setting, a console command, an order to a game
    or a native call. A commit either moves code or changes it, never both.

## Sign-off

Every commit carries a line `Signed-off-by: Your Name <email>` (`git commit -s`). With it you
state the Developer Certificate of Origin 1.1 (https://developercertificate.org): that you
wrote the change or have the right to submit it under the license of the part it changes.

## Contributor agreement

Asked once, before your first pull request to a part marked above. You accept it by ticking
the box "I have read and agree to the ROME VI Contributor Agreement 1.0" in the pull request,
which records your account, the date and the version of the agreement.

> ### ROME VI Contributor Agreement, version 1.0
>
> Between **you** (the person submitting, and the organisation you act for, if any) and
> **ROME VI** ("the Project").
>
> **1. What this covers.** Every contribution you submit to a ROME VI repository, now or
> later: code, documentation, translations, artwork, data and any other material
> ("Contributions").
>
> **2. You keep your copyright.** This agreement is a license, not a transfer. You may use
> your Contributions elsewhere as you wish.
>
> **3. Copyright license.** You grant the Project a perpetual, worldwide, non-exclusive,
> royalty-free, irrevocable license to use, copy, change, publish, perform, distribute and
> sublicense your Contributions and works based on them, **under any license terms the
> Project chooses**, open or closed, including the GNU General Public License, the ROME VI
> Source-Available License and commercial terms.
>
> **4. Patent license.** You grant the Project and everyone who receives ROME VI from it a
> perpetual, worldwide, non-exclusive, royalty-free, irrevocable license under any patent
> claims you can license that your Contribution, alone or combined with ROME VI, would
> infringe.
>
> **5. Your promises.** For each Contribution:
> - it is your original work, or you have the right to submit it on these terms;
> - if your employer or anyone else has rights in it, they have agreed to this;
> - it contains no code from a project whose license forbids these terms, unless you have
>   said so clearly in the pull request and the code goes into a part of ROME VI under that
>   same license;
> - it contains nothing taken from the game, from leaked or decompiled sources, and no
>   secrets or personal data;
> - you will tell the Project if you learn that any of this is no longer true.
>
> **6. Moral rights.** As far as the law allows, you agree not to assert moral rights against
> the Project's use of your Contributions under this agreement. The Project will credit
> contributors (clause 7).
>
> **7. Credit.** The Project credits contributors in its history and in its notice or credits
> file, under the name or handle you choose. You may ask to be left out.
>
> **8. No obligation.** The Project need not use any Contribution. You need not support yours.
> Contributions are provided "as is", without warranty.
>
> **9. Past contributions.** If you ticked "This also covers my earlier contributions", this
> agreement applies to everything you contributed to ROME VI repositories before today,
> including under their earlier names.
>
> **10. Law.** This agreement is governed by the same law as the ROME VI Source-Available
> License (its section 12.4).

Why the Project asks for this: most of ROME VI is published under a license that does not
allow redistribution. Without the right to choose the license of contributed code, one
contribution under different terms would block the Project from changing its own code's
license or moving code between its parts.

### For people who contributed before this agreement existed

Earlier contributions stay under the license they were made under. Code contributed under the
GNU General Public License stays under it, in the paths the root `LICENSE` lists under the GPL,
until the Project replaces it with its own.
