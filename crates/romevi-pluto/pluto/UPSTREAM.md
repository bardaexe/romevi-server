# Pluto, vendored

This folder is the `src/` tree and the `LICENSE` of Pluto, unmodified, byte for byte as git
exports them (`.gitattributes` keeps git from converting their line endings). Everything ROME VI
adds is outside it: `../build.rs`, `../shim/`, `../src/`. This file is the only one of ours in
the folder; `docs/design/refactor/pins/pluto.txt` holds a hash of every other file.

| | |
|---|---|
| Repository | https://github.com/PlutoLang/Pluto |
| Tag | `0.14.0` |
| Commit | `fd0b0bd8900fa957c954d27fcd45dee2bf77095b` |
| Taken | 2026-12-21 |
| License | MIT (`LICENSE`); Soup, in `vendor/Soup/`, MIT (`vendor/Soup/LICENCE`) |

## Updating

1. Replace this folder's contents (all but this file) with the new tag's `src/` and `LICENSE`,
   exported with `git archive <tag> src LICENSE`; record the tag, commit and date above.
2. `python scripts/pins.py --write` for `pluto.txt` (say why in the commit), and set
   `PLUTO_VERSION` in `../src/lib.rs`.
3. Build. If `lualib.h`'s `Pluto::all_preloaded` gained a library, the crate's test names it:
   leave it out with a stand-in in `../shim/romevi_pluto.cpp` (and its file in `LEFT_OUT` of
   `../build.rs`), or keep it after an audit (no access to the machine, memory inside the
   state's limit, no unbounded time inside one C call).
4. Grep the kept libraries (`lstrlib.cpp`, `ltablib.cpp`, `lbaselib.cpp`, `lmathlib.cpp`,
   `loslib.cpp`, `lcorolib.cpp`, `lutf8lib.cpp`) for `std::` and `pluto_checkstring` /
   `pluto_optstring`: a function that owns a C++ container and is on an allowlist is replaced
   in romevi-script's `sandbox/strings.rs` or removed. Then `cargo test`: the allowlist pin
   (`script-globals.txt`) names every new global and library function; decide each, and the
   C++ block-count test must stay at zero. The dump-format test and the token tests say
   whether `ingame/dump.rs` or `sandbox/lex.rs` must move.
5. Read upstream's changelog for new keywords (the runtime's keyword list, the editor's token
   data, the Pluto page and the migration page), changed defaults in `luaconf.h` (diff it
   against the previous tag: every new `PLUTO_*` macro is defined in `../build.rs` with its
   reason, or named there as left undefined on purpose), and a change of the Lua base version
   (mlua's binding must then match: compare `lua.h` with mlua-sys's `lua55` module).
6. A new keyword or a changed in-game language is a protocol bump; a library addition alone is
   not.
7. Run the speed report, update the notices (copyright years) and the docs' version number.

## ROME VI's patches

The files here are never edited. `../patches/` holds ROME VI's changes, one patch per file, and
the build applies each to a copy (`build.rs`, `PATCHES`); it stops when a patch does not fit the
file line for line. After an update, make each patch again against the new file, or drop it when
upstream has the change:

- `in-operator.patch` (`lvm.cpp`, `inopr`): the operator `in` on two strings searches in linear
  time.
