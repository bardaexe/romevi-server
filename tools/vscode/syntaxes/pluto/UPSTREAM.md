# Pluto's grammar, as upstream has it

The files in this folder are taken unmodified from Pluto's official editor integration:

| | |
|---|---|
| Repository | https://github.com/PlutoLang/Syntax-Highlighting |
| Commit | `fd4436a6cd84ffa77adef1f5ad9241047813f8a6` (2026-11-16) |
| License | MIT, Copyright (C) 2023-2026 PlutoLang.org, Ryan Starrett, Sainan (`LICENSE`) |
| Read for | Pluto 0.14.0 |

| File here | Upstream path | SHA-256 |
|---|---|---|
| `Pluto.tmLanguage` | `Pluto.tmbundle/Syntaxes/Pluto.tmLanguage` | `e10a91cd2d2fee49517b46cf15c0a8062077affe15ca668478cb6d2502df7ade` |
| `language-config.json` | `language-config.json` | `b14515bc3d3e05e4bac07ab5ef3ec379147295eecebed7d045f3d8a4d70f5bc0` |
| `LICENSE` | `LICENSE` | `71af3149ab5d9e953cfd9c7ac4a77459b094aa70907b364436d2dc37cafa3ae0` |

The test fixture `test/fixtures/pluto/visual-check.lua` is upstream's `visual-check.pluto` of
the same commit (SHA-256 `240a71e874c1a77ba5df7c9ab656eb333336385ad60445331c48d2086e6279a6`).

How the extension uses them:

- `Pluto.tmLanguage` is the grammar of language `lua` (scope `source.pluto`), so `.lua` files are highlighted as Pluto. `scripts/build.mjs` writes the copy the extension
  loads, `dist/syntaxes/Pluto.tmLanguage`: this file with the patches below applied in order.
- `language-config.json`: its two indentation patterns are set for language `lua` in a ROME VI
  workspace (`src/pluto/language.ts`).

## Patches

None. A gap in the grammar (a Pluto form the grammar test finds unscoped or `invalid.*`) is
fixed upstream first, with a pull request to the repository above. Until a commit with the fix
can be pinned, the fix is a unified diff in `patches/` (`NNNN-what.patch`, applied in name
order) and is listed here. The pinned file itself is never edited.

## Updating

1. Pick the upstream commit; read its history since the commit above.
2. Fetch it (`git fetch --depth 1 <repository> <commit>`) and copy the three files above with
   `git show <commit>:<path>` (byte for byte: `.gitattributes` keeps git from changing line
   ends), and `visual-check.pluto` into the fixture folder as `visual-check.lua`.
3. Write the new commit, date and hashes in this file and in `test/unit/grammar.test.ts`.
4. Drop every patch upstream now has; run `npm test` (the grammar test tokenizes the fixture
   and the samples, and checks that the patches apply).
