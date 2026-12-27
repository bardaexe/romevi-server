# Scaleform movies in the game's player

The game draws its UI with Scaleform GFx 4 and ActionScript 3 (no ActionScript 2 is installed: a
movie whose `FileAttributes` does not declare ActionScript 3 makes no instance). This note says how
the framework drives that player for movies of its own (`romevi_game::gfx`), what was read from
the supported build and its memory dump, and what only the game can answer. Every offset below is
an offset of the supported image; each function's first bytes and each class slot are checked
before the first call (`romevi_game::gfx::find`), and against the image file by
`ROMEVI_GAME_IMAGE=<image> cargo test -p romevi-game gfx::`.

Status: movies of resources load, are drawn over the game, answer `Set`, `Get` and `Call`, and go
away again in the game (seen on 2026-12-27). The development probe (`ROMEVI_GFX_PROBE`) and its tests
G1 to G8 have not been run; what they would still answer is under "Still unknown".

## What the loader asks of a file

- The signature `GFX` (the header check `+0x45C9600`): a file with `FWS` is refused.
- The first tag is `ExporterInfo` (1000) with version 0x0404. A file from a Flash compiler has none.

`romevi_session::gfx::as_loaded` gives a file both before the load: the signature, the tag as the
first one when it is missing, and the length in the header. The checks of a resource's movie file
allow the tag before `FileAttributes`.

## A movie's life

| Step | How | Thread |
|---|---|---|
| Load | `+0x5A99D30(loader, flags, "memory:$<address>,<length>,0:<tag>")` with the store's loader holder (`[store+0xB8]`, the same object as `[manager+0x88]`): its loader at `+0x08`, its flags at `+0x18`. The loader adds "wait" and "quiet" (0x80001) and returns a definition with one reference | The framework's frame (the store's own loads run on its streaming thread) |
| Instance | The definition's slot `+0xC0` (`+0x1723320`) with parameters built as the game's `+0x1723180` builds them from `[manager+0x48]` (no store slot: -1), "init first frame" off, the loader's action-control state (kind 3, holder slot `+0x18`, let go after with `+0x503E5C0`) and the manager's queue `[manager+0x98]`. The external interface the game sets is left out: a movie of ours calls nothing | The frame |
| First steps | As `+0x40420F0`: movie slot `+0x150(0)`; for ActionScript 3 (root `[movie+0x18]`, byte `+0x20` = 2) the two variables `scaleform.gfx.Extensions.noInvisibleAdvance` and `...enabled` set true; background alpha 0 (`+0x100`); the viewport (`+0x60`); one advance (`+0xB0`, 0 s, 2, true) | The frame, the movie held |
| Hold | Movie slot `+0xC8` with the calling thread's id (Windows's: `+0x4E73670` keeps the same, but VODKA puts its own function there), and 0 to let go: what the game's movie lock does | The frame |
| Each frame | Advance by the frame's time, at most one frame of the movie (definition slot `+0x48` is its frame rate); capture (`+0xB8`, true). The capture value goes to the drawable's holder (`+0xE8`), as the game's `+0x4042050` does | The frame, the movie held |
| Variables | Root slots `+0x188` set (sticky), `+0x190` get, `+0x1C8` invoke (up to 10 arguments on the player's stack). A path starts with `root.`, the movie's main timeline: without it the player finds nothing. Values are 0x30 bytes (type at `+0x18`: 0 undefined, 1 null, 2 bool, 3 int, 4 uint, 5 number, 6 string; 0x40 managed, let go with `+0xEAEC00`). A managed string's data is the address of a word that holds the C string's address | The frame, the movie held |
| Release | `+0xD8(movie, false)` (shut its rendering down) while the movie is **still in the draw list**: the render thread lets go of it when it next comes to draw it. `+0xE0(movie)` says when that has happened; then out of the list, and a few frames later the movie's reference (`+0x525FC10`) and the definition's (`+0xD07710`). The movie's deletion waits for the render thread: released before `+0xE0` says yes, the game stands still for good (seen three times) | The frame |

## Drawing

The framework's present hook runs on the runtime's side after the game's frame, without the
render context the game's display call takes from the render thread's own storage. Movies are
drawn instead **through the game's own list of movies to draw**:

- The list: an array at `[+0x74F76B0]`, its count at `+0x74F76AC`, under the lock `+0x74F7688`.
  The add `+0x102D7C0(drawable, screen)` writes the key (order `max([+0x58], 0)` on the screen,
  scale 1, the screen flag, a second flag from class slot `+0x18`) and sorts by order; the remove
  is `+0x102D8E0`.
- At the end of each update the game asks every drawable for a draw command (class slot `+0x98`,
  the game's `+0x542F330`; slot `+0xA0`, the command's size, 0x30) into one of three command
  buffers; the render thread runs them pass by pass, filtered by order (below 5000, 5000 to
  10000, 10000 and above) and the two flags.
- Ours is a 0xD0-byte drawable of our memory with a table of our own: the game's two functions in
  their slots, 0 for the second flag, a counting do-nothing function elsewhere. Its holder gives
  the build the movie (`+0xC0`) and the last capture (`+0xE8`); no control block (`+0x80`), the
  layer word 2 (`+0xC8`) every drawable of the dump had, and no advancing by the render thread
  (`+0xCF` = 0).
- The game's screen movies sat at orders 0, 1, 2, 10000, 1000000, 1000001 and 1000010 in the
  dump; the probe's default is 3.

## Built-in movies (probe only)

The manager's requests (`[manager+0x60]`, 0x18 bytes each, sorted by the name's hash, count u16
at `+0x68`) give a record; `+0x1723240(record, &slot)` its store slot (low 22 bits); the store's
pool (`+0x38` entries of 0x120 bytes, `+0x44` count, `+0x60` used bits) its definition at
`+0x08`. Names seen there: `hud`, `minimap`, `phone`, `generic_movie`, `input_icons`,
`map_scripted_movie`, `blip`, `gfxfontlib_efigs`. Tags in the store's paths are slot numbers, not
names.

## Fonts and icons

The loader resolves an import whose name matches a store entry to that entry's `memory:` path,
with `gamepad_icons.gfx` (the icon movie) special-cased. The font library's exports are classes
named `fontlib.gfxfontlib_efigs.Main_<font>` (`Main_gta_art_deco_regular`, `Main_futura_book`,
`Main_pricedown` and others); the icon movie's buttons `platform_xbsx.input_icons.Main_Button_<n>`.
Which import name a movie of ours must use is what G5 answers.

## Still unknown

- Whether an instance survives the game's UI rebuilds (language, resolution).
- At which order relative to the HUD a movie is drawn, and at what cost.
- Whether the loader inflates compressed movies (`CWS`/`CFX`): until then only uncompressed files.
- How a movie reaches a render target in the world, and how input reaches one.
