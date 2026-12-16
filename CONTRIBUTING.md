# Contributing to ROME VI

Thank you for helping. Please read this page before opening a pull request.

## The license of your contribution

ROME VI is free software under the GNU General Public License, version 3 or (at your option)
any later version (`LICENSE`). Contributions are accepted under that same license: what you
send is licensed under GPL-3.0-or-later, like the code it changes ("inbound = outbound"). There
is no contributor license agreement to sign. You keep the copyright in your work; the commit
history credits you, and `NOTICE.md` can too, under the name or handle you choose.

## Sign-off (Developer Certificate of Origin)

Every commit carries a line `Signed-off-by: Your Name <email>` (`git commit -s`). With it you
state the Developer Certificate of Origin 1.1 (https://developercertificate.org): that you
wrote the change, or otherwise have the right to submit it under GPL-3.0-or-later. Use your
real name or the handle you are known by. A pull request whose commits are not signed off is
not merged.

## Rules for every contribution

1. **Your own work, or credited.** Do not paste code from decompiled programs, from leaked
   sources or from the game. Code or data from another project is welcome only under a license
   that GPL-3.0-or-later can include (the GPL itself, or a permissive license such as MIT, BSD,
   Apache-2.0, ISC or Zlib): say so in the pull request, keep its notice, name its source in the
   file's first lines and add it to the credits in `NOTICE.md`.
2. **No game content.** No files, pictures, sounds or text from the game.
3. **No secrets.** No keys, tokens, passwords, server configuration or personal data, in
   code, tests, logs or screenshots.
4. **Keep notices.** Do not remove or change copyright, license or credit lines. A new source
   file starts with a copyright line and `SPDX-License-Identifier: GPL-3.0-or-later`
   (`python scripts/check-licenses.py --fix` adds them).
5. **No magic numbers.** A number whose meaning is not obvious gets a named constant with a
   short comment saying what it is (for game offsets and hashes, also where it comes from).
   Obvious numbers (0, 1, a clear index, a loop step) can stay.
6. **No cryptic short names.** Names say what the thing is. Do not bind a long path or value to
   a short name to save typing (not `D = rust.machine.defines`); imports are fine, cryptic
   aliases are not.
7. **AI-assisted code** is welcome if you have read it, understand it, and can sign it off.
8. **Security problems** are reported privately, not in a public issue: through "Report a
   vulnerability" on the repository's Security tab, or the support page of the ROME VI portal.
9. Tests pass and the code is formatted (`cargo fmt` on the whole crate) before review; `python scripts/check-licenses.py` passes.

## Names and logos

The GPL covers the code, not the names "ROME VI" and "Rage Online Modding Engine VI" or the
ROME VI logos and artwork: see `TRADEMARKS.md`. Do not add other projects' logos or brand
artwork.
