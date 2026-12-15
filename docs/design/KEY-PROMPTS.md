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
