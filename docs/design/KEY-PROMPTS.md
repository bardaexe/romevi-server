# Key prompts: the player's own keys in the game's prompts

The game is a console title: every button prompt is an icon of one UI movie (the "icon movie",
28 KB), picked by a class name `platform_xbsx.input_icons.Main_Button_<N>` (N = 4..39, 58, 59: one
number per pad button, stick or direction). Runtimes redraw that movie as key caps, but name one
key per pad button, frozen at the game's start, whatever the situation. The framework takes the
prompts over so that they show the player's real keys, live.

## Phase 0: what the first in-game session answers

The hooks are built so that one session with `ROMEVI_PROMPTS_TRACE=1` answers every open
question, and so that anything unexpected leaves the runtime's own prompts:

| Question | Where the answer shows in `framework.log` |
| --- | --- |
| Which jump the runtime wrote at the lookup's entry (none, `E9`, `FF 25`) | `prompts trace: the movie address pointer holds ...; the class lookup's entry [...] (Title / NearJump / AbsoluteJump)` |
| Whether the movie address pointer held the game's function or a runtime's hook | the same line |
| When the icon movie loads, by which kind of request, and how often | `prompts trace: movie request kind 0/3, name ..., answer ...` |
| How often the title looks an icon class up (per show or cached) | `prompts trace: icon lookups in the last 30s: [...]` |
| Whether the framework's live icons construct their picture on a change | `prompts trace: lookup "romevi_probe.I<N>" tried as ...: found` and the prompts on screen |

Unrecognised bytes at the lookup's entry, or a pointer that leads to no code, refuse the hooks
before anything is written (`prompts: not placed, the runtime's prompts stay: ...`).

The lookup is replaced (a detour that can call on twice), not hooked with a before-routine: a
before-routine can only change the name, and a name of ours that the movie served does not export
must fall back to the title's own, as the runtimes' hooks do. The fifth argument (the name's
length) is then a plain parameter, and no stack slot needs measuring.

## The design as built

Four points of the title (offsets in `docs/framework/GAME.md`, `crates/romevi-game/src/prompts.rs`):

- **The movie address pointer slot** (`+0x62F3388`). The UI runtime builds a movie's address
  through it. The framework's function calls what the slot held first (the game's function, or a
  runtime's hook that answers with the runtime's own copy), then acts on two request kinds:
  kind 0, the store handing a movie over (the icon movie is kept: `is_icon_movie`, by its class
  table), and kind 3, a movie loading another by name (when the name loads the icon movie, the
  answer is rewritten with the string assign function to `memory:$<address>,<length>,0:romevi:<name>`,
  the framework's copy, which lives for the process).
- **The class lookup** (`ApplicationDomain.getDefinition`, `+0x58F2B90`), replaced by a detour
  chained to whatever is at its entry (the title's bytes, a runtime's `E9` or `FF 25` jump; see
  `callhook::chain_detour`). The handler gives up to two names to try in place of the asked one;
  the first that finds a class wins, else the asked name is looked up as it was.
- **The icons in a line of text** (the call at `+0x2A52FBC` of `+0x59AB40`). A tip, a help text or any
  other text with `~INPUT_...~` in it gets its icons from the game's own code, which makes an instance by
  class name and never asks `getDefinition`: without this, those showed the movie's own classes, the
  Xbox pictures. The call goes to the framework's function, which makes the live class, or the one asked
  for when that cannot be made. When the call is not the expected one, only the icons in text keep the
  Xbox pictures.
- **The string assign** (`+0xEBBA60`), called only to write the answer above.

The player's other entry points (the movie loader that reads these `memory:` addresses, instances,
variables, the list of movies to draw) are in `romevi_game::gfx`, described in `GFX.md`.

The copy (`romevi_prompts::movie::build`) is the title's movie with these classes added, each a
copy of one of its sprites:

| Class | What it shows |
| --- | --- |
| `romevi_xbox.Main_Button_<N>` | the title's own picture of icon N |
| `romevi_ps.Main_Button_<N>` | the PlayStation symbol of icon N |
| `romevi_key.K<cap>` | one key cap per key with a label (virtual key code), and `256`..`260` for the mouse (`Mouse`, `M↑`, `M↓`, `M←`, `M→`); all drawn into A's icon |
| `romevi_multi.Main_Button_<N>` | an icon of several controls (a stick's or the direction pad's directions) lettered with their keys on foot |
| `romevi_live.Icon<N>` | the live icon N |

A live icon (`romevi_prompts::live`) is a sprite with one child. Every frame (a weak
`enterFrame` listener) it looks up `romevi_probe.I<N>`; the framework's lookup answers with the
class to show now, then the Xbox picture. When the class differs from the one shown, the child is
replaced by a new instance of it (construct-on-change); otherwise nothing more happens. The
title's lookups of `platform_xbsx.input_icons.Main_Button_<N>` are answered with the live class.

Which class the probe answers (`romevi_prompts::choose`): look x situation x table, all atomics,
no lock and no allocation on the UI runtime's thread.

- **Look**: the bindings file's `Prompts` line (`auto`, `keys`, `xbox`, `playstation`), else
  `LARP_PROMPTS`, else automatic; automatic follows the device used last, the keyboard and mouse until a pad is used: a
  pad that is only connected can be a virtual one of a keyboard's or mouse's own program (`romevi_prompts::device`;
  the client's `prompts/devices.rs` reads XInput and raw HID game pads, `pages::host::keys_for_functions`
  the keyboard and mouse).
- **Situation**: menu and map from the host's `native_ui` bits each frame (`attach/tick.rs`); the
  vehicle and seat from the local player's reading (`frame/schedule.rs`), the vehicle's kind from
  `IS_THIS_MODEL_A_BOAT` / `_HELI` / `_PLANE`, asked once per model.
- **Table** (`romevi_prompts::rules`): for each situation and pad control the first key with a
  cap. Menus and the map: the control's keys without mouse buttons and wheel, menu keys (Enter,
  Backspace, Esc, Tab, arrows) first (the owner's decision 1). On foot and as a passenger: the
  control's keys, the sprint key first for A when it taps or holds A. Driving, in a boat and
  flying: as the runtime remaps the keys (`rules/fork.rs` from the fork's `eval_pad`;
  `rules/vodka.rs` from VODKA v0.7.x `driving_keys_of`, for the self-hosted framework on an
  unmodified VODKA, which is not wired yet). The right stick's directions show the mouse outside
  menus.

The bindings file (`LARP_MNK_BINDINGS`) is read with the launcher's own rules
(`romevi_prompts::bindings`, a copy of the launcher's `mnk_bindings.rs` parts; a test compares the
two key tables when the launcher's repository sits beside this one), every 300 ms, applied once
two reads agree. A change rebuilds the table at once; the grouped icons are lettered again at the
next load of the icon movie.

**Re-check at each VODKA update**: `rules/vodka.rs` against VODKA's `mnk.rs` (`driving_keys_of`),
and `rules/fork.rs` against the fork's `eval_pad`.

Fallbacks: no bindings file, or a movie that cannot be built: nothing is redirected and the
runtime's prompts stay. A key with no cap (no label, or a glyph missing from the host's fonts)
passes to the control's next key, then to the pad's picture.
