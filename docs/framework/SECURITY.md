# Who is trusted, and what the game does about it

A player joins servers run by strangers. This page says what a server can make a player's
game do, what it cannot, and where each rule is enforced. It describes the framework
(`romevi-client.dll`, `romevi-lua.dll`, `romevi-nui.exe`); the server's own side is in
[HOSTING.md](../HOSTING.md).

## The two rules

1. **The server owns the game session.** The server says what happens; the game carries it
   out and answers. The game never asks the server to run something on its behalf.
2. **Only ROME VI's own code is trusted.** A server, its resources, its scripts and its
   pages are not. Whatever a server sends is data to be checked, or code to be run in a
   sandbox, never something the framework takes on trust.

The player's computer is protected from the server. The server is not protected from the
player: a player controls their own game, so a server treats everything a game sends as
that player's word (see "What the game sends").

## What a server can do to a player's game

Inside the game it is in charge: that is the point of rule 1. A server can

- place and move the player, and decide when others see them;
- run any named script native of the game with any arguments, as often as it likes;
- show its resources' pages over the game and take the keyboard and mouse for them;
- run its resources' in-game functions (code the server script wrote) in the game.

So a server can make its own session unpleasant or pointless (kill the player, cover the
screen). The player's answer to that is to leave; the framework's job is that leaving is
always possible and that nothing outlasts the session or leaves the game's process.

## What a server cannot do

| It cannot | Because |
| --- | --- |
| Run code of its own in the game's process | Natives are called by table lookup; scripts run in the sandbox below; pages run in another process |
| Call a native that is not registered under a name | `romevi_natives`: the server's request is looked up in the build's table, refused if the native has no name there or is refused there (`deny`: the two known to crash, and one that takes a script array), and its handler must identify itself in the running game (`romevi-client/src/game/natives/execute.rs`, `romevi-game/src/natives.rs`) |
| Hand the game an address | Arguments are laid out by the game from typed values. A pointer parameter gets a string or a buffer the game makes, in the call's own memory; a number for a one-cell `int`, `Any` or handle is cut to 32 bits, and the game refuses one that points into memory in use below 4 GiB (see [below](#what-a-number-given-to-a-native-can-be)) |
| Crash the game without a word, or freeze it, with a bad argument, in the common case | Every native call is guarded (`romevi-game/src/image/guard.rs`): a hardware fault inside the native is caught, and the game ends with the resource, the native and its arguments named rather than freeze on the native lock. See the limits below |
| Wear the game down with natives until calls are dropped | Every call is laid out in one fixed arena that is emptied after it (`romevi_natives::Scratch`); nothing natives are given grows over a session. Were it ever to run out, the game ends rather than drop a call |
| Read or write the player's files, start programs, open sockets from a script | The sandbox has no `io`, `os`, `debug`, `package`, `require`, `load`, `loadfile`, `dofile`, `collectgarbage` or `string.dump`, and loads source text only, never bytecode. The libraries that reach the machine are not compiled into the program |
| Freeze the game or exhaust its memory from a script | 16 MiB a resource, and running out stops the thread even if the script catches the error; 100,000 instructions a run of a thread or handler, then it is stopped; 2 ms a frame for all in-game functions together; string patterns and searches count their steps on the same instruction budget, so none can hold the game inside one call |
| Let one resource read another's state | One state a resource; a page is a site of its own (per server and resource) and a callback needs its page's own secret |
| Reach the player's files, devices, clipboard or network through a page | The page program runs locked down ([Pages](#pages)): an AppContainer without the player's files or devices, a job without the clipboard, the engine refusing every site the page's manifest does not list |
| Keep anything after the player leaves | Pages, queued natives, orders and script states are dropped when the session ends; the page cache holds files by their hash only |

### Limits of the native guard

The guard catches a native that faults: a null or wild pointer, a division by zero, an
illegal instruction. It does not catch a native that never returns, one that overflows
the stack, or one that writes through a pointer that happens to be valid and so damages
the game without faulting. A native stopped half-way does not undo what it had done: it
may leave a structure half written, and the game may misbehave or stop later. Every
native holds the game's native lock while it runs, and one stopped by a fault may never let
it go: the next native would wait forever. So after any fault inside a native the game ends
at once (`platform::fatal::end`), naming the resource, the native and its arguments, rather than
freeze at the next native or go on with a native's work half done. The log also says whether
the lock was still held (`romevi-game/src/image/lock.rs`, believed only once the framework's check
of the lock agreed). Other locks a native may take are not checked. The guard turns the usual
crash into a clear ending; a server that wants to break the session it runs still can.

Natives are GTA VI's own script functions, the same ones the game's own scripts call.
Which of them can reach outside the game (files, network, the shell) has not been
reviewed one by one; the two known to crash and one that takes a script array are refused, and the list of refused natives
(`deny` in `natives.tsv`) is where others go.

### What a number given to a native can be

A native reads its arguments as the game's script VM wrote them, and some natives read a
number as an address. So that no number a script gives can be one, three things hold for
every call: the server's, the in-game functions' and the framework's own.

**Numbers are 32 bits.** A number for a one-cell `int`, `Any` (1,192 parameters) or handle
(`Cam`, `Blip`, `Volume`, `Prompt`, `ScrHandle`, `Interior`, `ItemSet`, `AnimScene`) is cut to
its low 32 bits, on the server (`romevi_natives::prepare`) and again in the game,
which takes nothing from the server on trust (`marshal`). The upper half of the cell is zero:
`-1` is `0xFFFFFFFF`, as the native reads an `int`. A fraction in `Any` is a float's 32 bits.
Two kinds keep all their bits, because the table, checked for this, says they are not
addresses: model keys (`Hash64`, 17 natives such as `REQUEST_MODEL`) are 64 bits and entity
references (`Entity`, `Ped`, `Vehicle`, `Object`, `Pickup`) 128 bits in two cells. `Hash` is a
32-bit hash anyway. A name given for a `Hash` or a model key is hashed into that number on both
sides (`joaat`, `model_key`): it never reaches the native as a pointer. Strings and the buffers natives write into are ROME VI's own pointers,
made for the call; they are not script numbers.

**Below 4 GiB, what is in use is refused.** In the game each number is checked just before
the call (`romevi-game/src/image/memory.rs`): Windows is asked what is at that address, and one that
points into committed memory is refused, with an error naming the native, the parameter and
the resource that asked. A number that passed points at free or reserved-but-empty memory, so
a native that reads or writes through it faults, and the guard ends the call
(`romevi-game/tests/low_memory.rs` checks numbers a MiB apart through the whole range).

Which `int` a native's handler only uses as a whole number, such as a bone, a count or a hash, was
read from the handlers' own code by `tools/natives/plain_numbers.py`
(`romevi-natives/data/plain-numbers.tsv`); the list holds only for the executable it was read from.

The low 4 GiB used to be reserved, no-access, when the framework attached, so that nothing
could ever be mapped there. The game allocates below 4 GiB itself: with all of it taken it
stopped on an out-of-memory check half a second after the framework attached. The check at
each call replaced it.

**A call's memory is its own, fixed, and given back.** Everything ROME VI makes for a call
(the argument and result cells, the strings, the buffers) is taken from one arena of
128 KiB, above 4 GiB, that ends at a page nothing may read or write, and the arena is wiped
and emptied when the call ends. It is sized for the largest call the table allows (every
string at 4,096 bytes: 86,992 bytes, checked against every native that can run by a test), so a
long session never creeps towards a limit: a million calls of every shape use exactly the
memory of the first thousand (`romevi-natives/tests/flat_memory.rs`). A native that writes
past the end of the arena faults on that page and the guard catches it. If the arena ever
ran out anyway, or could not be had, that would be a bug in ROME VI, and the game does not go
on dropping calls: it logs the reason, tells the server which resource and native it was
running (`game.ended`, if the connection allows), leaves the server, and closes with exit
code 70 (`romevi-client/src/platform/fatal.rs`).

What this does not cover:

- **Memory committed between the check and the call.** The check runs on the game's main
  thread just before the native; another of the game's threads could commit memory at that
  address in between, and the native would reach it.
- **Under Wine or Proton** much more of the low 4 GiB is in use; it is refused the same way.
- **`Hash` values are not checked** against what is mapped: hashes are spread over all
  32 bits, and refusing one that happens to match mapped memory would refuse real model
  names at random. A native that read a `Hash` as an address, against its type, could reach
  memory in use below 4 GiB.
- **Model keys and entity references** go through whole. Their types were checked; a native
  that nonetheless read one as an address would read where it points.
- **Within the arena** a native that writes past its own buffer into the next string or
  buffer of the same call is not stopped; only the end of the arena is guarded, and the next
  call starts from zeros.
- **The guard's own limits** above still apply to the fault a bad number causes.

## What the game sends

Only these to the server, and nothing a server did not set up:

- its player's state, every 25 ms or as often as the server says: position, heading, velocity, gait and action flags, the
  character's model, the vehicle and seat they are in (the vehicle's model, place, rotation and
  velocity), the weapon in hand, health and its maximum, and where they aim; and that it
  reached free roam;
- its player's shots and blows (`fight.shot`): the weapon, the ray, and the player and point
  each hit as the game saw it. The server judges them and decides the damage; a game names
  no amount, and the server's orders only set health in the games concerned;
- with each state, the state of the shared vehicles the server gave its game to simulate
  (place, rotation, velocity, health, engine, lights, siren, wrecked): at most 16, for the
  generation the server gave, taken only from the simulating game;
- a car from traffic its player drives, proposed for the shared world (`vehicle.propose`: its
  model and state), the seat its player asks for in a shared vehicle (`vehicle.seat`), and that
  its player left one (`vehicle.leave`). The server decides each; a proposal or a seat is
  refused unless the player is in the world and within 10 m, a game brings in at most 4
  vehicles, and resources may refuse any of them;
- with each state, the state of the shared peds and physical props the server gave its game to
  simulate (place, heading, velocity; a ped's health and death), in the same 16. A ped's
  health in a report can only lower what the server keeps; an invincible or dead ped's is not
  taken; a prop's report moves it only;
- that a shared ped it simulates finished the task the server gave it (`ped.task`: the ped and
  the task's number), taken only from the simulating game and for the current task;
- the hits of the shared peds it simulates, in `fight.shot` with the ped as `shooter`: taken
  only from the game that simulates that ped, at most 30 a second per ped, and judged as the
  player's own are;
- that its player reached a shared pickup (`pickup.take`): the server gives it only to a player
  in the world, alive and within 3 m, once, and resources may refuse it;
- pedestrians and cars its own population made (`street.propose`, phase 5: kind, model, place,
  rotation, velocity, health, appearance; someone seated names the car and seat), at most 32 a
  packet. The appearance is only kept as its kind has it (a pedestrian's outfit, a car's dirt
  from 0 to 15), and another game asking for it (`street.appearance`, at most 64 ids) is told
  only of the streets' own of its routing bucket. The server takes one
  only in a cell it gave that game to populate, within 150 m of its player, with a finite state on
  the map and no other of its kind within 2 m, and only under the owner's limits a cell
  (`street_cell_peds`, `street_cell_vehicles`) and a game (`street_player_peds`,
  `street_player_vehicles`), and 2048 in all; nobody near for 5 s, they go. A game cannot make a
  street entity another game's, give it health beyond the ped's maximum, or keep it alive by
  proposing it again: it is one entity like the others, reported only by its simulating game;
- what exploded, was launched by its player or caught fire in it, and was not the server's
  order (`blast.explosion`, `blast.projectile`, `blast.fire`): the type, the place, the
  velocity of a launch, whether its player is to blame, at most 20 a second. The server
  decides each, orders the other games in range to show it, and computes any damage to players
  itself from distance; a game names no amount, and its own explosion and fire damage to its
  player is withheld for the server's orders. A shared vehicle is named only by the game that
  simulates it;
- that its player started or stopped burning (`blast.burning`), which the server takes like a
  fire on them (counted in the same 20 a second), and once a session whether its game hooks are
  on (`game.hooks`): a game that says they are off takes no burn damage from the server, as its
  own fire damage reaches its player unwithheld;
- that it is ending itself because its memory for natives ran out, with the resource and
  native it was running, once, before it leaves (which should never happen; see above);
- the answer to a native the server ran, once, to the server that asked;
- that it carried out a spawn the server ordered (the spawn's one-time token);
- what the player did in a page: a callback the resource registered (`Nui.OnCallback`), at most
  60 a second;
- what an in-game function the server ran gave back (its results, or its error), once, to
  the server that ran it, and what it reported while running (`Server.Report`): at most 30
  reports a second and 16 KiB each, dropped past that. A server takes a report as the player's
  word, never as a request to run something.

To the portal, not through the server: telemetry, the player's position ten times a second,
their actions, shots, and the server's orders the game carried out, as the portal's
`docs/telemetry.md` sets out. Neither a server nor a player turns it off; the player accepts it in
the launcher before their first join. A server cannot read it, redirect it or add to it.

What the server sends of other players and shared vehicles, peds and objects (their state in
views) only moves the framework's own stand-ins and copies; a server's numbers never reach a
native as an address. A native call may name a shared vehicle, ped or object by its server id,
or a player by theirs: the game replaces it with its own copy of that entity (for a player,
their ped here: the local player's own, or the stand-in of another), and refuses the call when
it has none. That reaches only the local player, the copies the framework made, and the cars
the player brought into the shared world.

The game does not ask for a native, a function or a file to be run. It downloads what the
server lists (a page's files), each checked against its hash and the size limits before use,
and compiles the in-game functions the server defines, as text.

## The script sandbox (in-game functions)

`romevi-lua.dll` is loaded when the server first sends an in-game function. For each resource
with in-game functions:

- a state of its own of Pluto 0.14.0 (a superset of Lua 5.5), with `table`, `string`, `math`,
  `utf8` and `coroutine`. Each library, and the globals, keep only what a list names
  (`romevi-script/src/sandbox/allowed.rs`), so a later Pluto cannot add a function unseen;
- no `io`, `os`, `debug`, `package`, `require`, `load`, `loadfile`, `dofile`,
  `collectgarbage`, `string.dump`; code is compiled from text, bytecode is refused
  (only ROME VI's own API is kept compiled, made from its source by the same process). An in-game
  function arrives as its source text (`fn.define`), never compiled;
- 16 MiB of memory. Running out stops the thread that did it even when the script catches
  the error (`pcall`, `xpcall`, `coroutine.resume` and `coroutine.close` hand every other
  error back, not that one); an in-game function's run then fails;
- 100,000 instructions for each run of a thread or a handler (`Nui.OnCallback`,
  `Server.OnMessage`), after which that thread is discarded (the hook yields, which `pcall`
  cannot hold back). A thread stopped so does not run its `xpcall` handler, and `__gc` is not
  available to scripts. 2 ms a frame for all resources' threads together, the rest waiting for
  the next frame;
- `string.find`, `rfind`, `match`, `gmatch` and `gsub` run on a matcher of ROME VI's own
  (`romevi-script/src/sandbox/pattern.rs`, Lua's, step for step) that counts each step
  against the same instruction budget: any pattern runs, none can hold the game, and one
  that would is stopped with the thread;
- natives through the same checks as the server's, by name only.

**What the build leaves out, and why.** Pluto brings libraries for files, HTTP, sockets, native
code, WebAssembly and more. None of them is compiled into the server or the game, nor are `io`,
`debug` and `package`. Hiding them from scripts would not be enough:

- Pluto runs some library functions **while it compiles a script** (`$name.func(...)`), from a
  table in the parser and whichever libraries the state opened. With the libraries left out, those
  names have no functions and such a line does not compile. What works while compiling is `$math`,
  `$tonumber`, `$tostring` and `$define`; `$include` is refused.
- Pluto's C++ code can hold memory outside the state's limit. No function a script can reach holds
  C++ memory when it raises an error: the ones that would are ROME VI's own
  (`sandbox/strings.rs`, `sandbox/library.rs`).
- A few functions reach the state's own workings: `wcall` replaces its warning function, `callonce`
  writes to its registry, `coroutine.sleep` holds the thread on the clock, `dumpvar` and
  `exportvar` build text without a limit. None is given to scripts.

Pluto's sources are kept as upstream has them, pinned by a hash. One named patch is applied when
building (`crates/romevi-pluto/patches/in-operator.patch`): it gives `in` on two strings a search
whose time is linear in the two lengths.

**The string functions.** What each may cost:

| Function | Time and memory |
| --- | --- |
| `find`, `match`, `gmatch`, `gsub`, `rfind` | ROME VI's matcher; every step counts against the instruction budget |
| `contains`, `split`, `partition`, `replace` | ROME VI's; the search is linear in the two lengths in the worst case and counts against the budget |
| `in` on two strings | The same linear search |
| `lower`, `upper`, `strip`, `lstrip`, `rstrip`, `truncate`, `formatint` | ROME VI's; linear, the result inside the memory limit |
| `fromhex` | ROME VI's, written in the scripts' own language: its steps count |
| `format`, `uformat`, `pack`, `unpack`, `packsize` | Lua's; `uformat` is `format` |
| `startswith`, `endswith`, `casefold`, `isalnum`, `isalpha`, `isascii`, `islower`, `isupper`, `iswhitespace` | Pluto's; one pass over the text |
| `tohex`, `span`, `sub`, `reverse`, `byte`, `char` | One pass; the result is inside the memory limit |
| `rep` | The bytes it writes count against the budget; the result is inside the memory limit |
| `levenshtein` | Pluto's; the two lengths multiplied, which counts against the budget, in a table of that size inside the memory limit |

**Handlers and finalizers.** A thread stopped by the limit does not run its `xpcall` handler, and
`__gc` is not available to scripts: a metatable may have the field, but it is never called.

**Loops as long as an argument says.** `table.insert`, `remove`, `move`, `concat`, `unpack`, `sort`,
`sorted`, `create` and `range` go through as many places as a range or a length names. The places
are counted before the call and charged to the instruction budget, on the server too. A table with
a `__len` of its own is worked on step by step in the scripts' own language, so a length it makes up
runs into the limit.

A server script has the same functions, but Lua's own `find`, `match`, `gmatch` and `gsub`: a server
trusts its own resources.

**Memory.** The 16 MiB limit counts everything a script makes. Outside it is only what the compiler
uses while it reads a script. That is bounded by the text (64 KiB for an in-game function, 1 MiB
for a file on the server) and freed on every path, also when the text does not compile. Tests count
the blocks held outside the limit before and after calls that fail, and want no difference.

What a resource's code can reach there, and nothing else: an in-game function has natives
(`Native.<Domain>.<NAME>(...)`), the keys held (`Key.IsDown` and the like, nothing while a page
has the keyboard), its resource's page in this game (`Nui.Send`, `Nui.SetFocus`,
`Nui.OnCallback`), `Thread.Wait`, `Timer.Now`, `Server.OnMessage` and `Server.Report`, `Json`,
`Hash`, the vectors, `Resource.Name`, and the resource's other in-game functions. No players, no
entities, no hooks, no events, no files, no network, no storage, no other resource's state.

## Pages

A page's HTML, CSS and JavaScript run in `romevi-nui.exe`, a separate process, never in
the game. Each resource's page is a site of its own, `https://<resource>.<server>/`: its
script runs on a thread of its own, its storage (local storage, cookies, IndexedDB) is
its own for each server and resource, kept in memory while the program runs and never
on the player's disk. A page talks to its server through registered callbacks, which
carry a secret only that page is given, and to nothing in the game.

The program reads nothing of the player's. There is no web server and no socket: the
engine asks the program about every request before it makes it (`romevi-nui/src/web.rs`),
and a file of a page is read by the game (`romevi-client/src/pages/host/`), only if the page
shown lists it, checked against its hash, and handed over the program's pipe. Everything
else is refused:

| A page cannot | Because |
| --- | --- |
| Load anything but its own files, and the sites its manifest lists | Every request is decided before it is made: its own address, `data:` and `blob:`, the holder of the frames, and `https://` or `wss://` to a site in `ui_sites`; anything else fails as a network error. The page's HTML carries the same as a content security policy |
| Reach a site over plain `http://`, on the player's network or on this PC | `ui_sites` takes `https://` host names only, not addresses or local names; the program's AppContainer has the `internetClient` capability at most, which is the internet without this PC or its network |
| Reach the network at all when no page lists a site | The program is started without any network capability: Windows refuses its sockets |
| Open a window, a popup or a dialog, leave for another address, download | Frames are sandboxed (scripts, storage and forms only), new windows are never made, navigation is refused outside the pages and their sites, the top is the holder's only |
| Use the camera, the microphone, the player's position, notifications, gamepads, Bluetooth, WebRTC, WebXR, WebGPU, service or shared workers | Turned off in the engine; any permission asked is refused; the AppContainer has no device capability |
| Read the player's clipboard | The pages have a clipboard of their own, in memory; the job refuses the system clipboard |
| Read another resource's page, storage or callbacks | Each is a site of its own; a callback needs that page's secret |
| Take all the PC's memory or processors | The job caps the program at 2 GiB and two processors' worth (or half of the PC, if more); each page's JavaScript at 256 MiB. The program runs above normal priority (so the game, which fills every core, does not starve it), and the cap is what still holds it to its share |
| Hang the pages | The holder asks each page every second whether it answers; one that does not for 10 seconds (30 while it loads) is left out and the program started again without it, since a script that never returns cannot be stopped otherwise. A program that stops answering (no word for 45 seconds, or its main loop stuck for 20), crashes or runs out of memory is started again. After five times in ten minutes each next start waits, from a minute up to five; a program that runs five minutes clears that |

The program itself is held by Windows (`romevi-nui/src/launch/`):

- an **AppContainer** (`ROMEVI.Pages`): it reads its own folder (`framework\nui\`, which
  the game grants it) and Windows's, writes only its own folder under
  `%LOCALAPPDATA%\Packages\romevi.pages`, opens no other program's objects, and has
  no file of the player's and no device;
- a **restricted token** under it: no privileges, Administrators only to deny;
- a **job**: one process (no child: GStreamer is told to look at its plugins in the
  process, and could not start a helper anyway), the memory and processor caps above, no
  clipboard, no changes to the desktop or the display, no other process's windows; it
  ends with the game. The processor cap is half of the PC (at least two processors'
  worth), a hard cap: a quarter froze busy pages for a tenth of a second or more beside a
  game that fills every core. The program itself is in the above-normal priority class: a
  page that spins its script gets the processor sooner, but never more of it than the cap;
- **mitigations**: no extension points (DLLs Windows would inject), no image loaded from
  the network or written by a low process, heap corruption ends it. Strict handle checks,
  which an AppContainer has on by default, stay on: any use of a handle that was closed ends
  the program (`0xc0000008`) instead of letting the call fail.

**Strict handle checks are the player's choice** (launcher: Settings, "Strict handle checks
for server pages"; the framework switch `ROMEVI_PAGES_STRICT_HANDLES`, default `1`). Some
graphics drivers (seen with NVIDIA's OpenGL driver) use a handle they closed themselves while
they set up OpenGL in the program; with the checks on that ends the program, so server pages
keep crashing and, after five times in ten minutes, are gone for minutes at a time while each
next start waits. With `0` the program
is started with `STRICT_HANDLE_CHECKS_ALWAYS_OFF` added to its mitigations: such a call fails,
as in any other program, and the pages go on. What is given up is one layer of defence in depth:
a page that broke into the engine and reached a stale handle by mistake is no longer stopped on
the spot, the call only fails. Everything else above (AppContainer, restricted token, job, the
other mitigations) is unchanged, and the handles the program has are still only its own. Turn
it off only when server pages keep crashing on that PC (`framework.log` says the host ended
with `0xc0000008`); `framework.log` says at each start which way it is.

Its only links to the game are two anonymous pipes and the picture's memory (unnamed),
handed to it when it starts and to nothing else (not even the game's standard handles; the
game's own ends of the pipes are never inheritable). `cargo run -p romevi-nui --example probe`
tries, from inside the same sandbox, what a page that took over the engine would try (the
player's files, a program on this PC, the internet, another process, the clipboard, a child
program, 4 GiB of memory) and prints what held.

A page's sound and video are decoded in that process too (GStreamer, see the framework
README), from plugins in the program's own folder only: never a GStreamer installed on the
player's PC, never `GST_PLUGIN_PATH`. H.264 video is decoded by Windows' own decoder (Media
Foundation's, `msmpeg2vdec.dll`), loaded into that same process and held by the same
sandbox; it may decode on the graphics card through Direct3D 11, which an AppContainer is
allowed (nothing of the sandbox was opened for it). A broken or hostile media file can at
worst end that process, never the game. The pages' volume is set on the host's own Windows
audio session from what the game measures; a page cannot raise it.

**No remote debugging.** Servo can be inspected with Firefox's developer tools over a TCP port. It
stays off, for everybody (`devtools_server_enabled` in `engine.rs`):

- Its tools list only a view's top document. Every page of a resource is a frame in the holder, so a
  developer would see the empty holder and none of their pages, unless the protocol's packets were
  rewritten on the way.
- The port runs any script in any page for whoever connects. On Windows the AppContainer keeps other
  programs from it, so a bridge out of the container would be needed that tells the player's own tools
  from every other program and web page on the PC. Under Wine nothing would keep them away.

What pages write to their console, with resource, file and line, is in `framework.log` instead.
`ROMEVI_NUI_CONSOLE=1` (every line) and `ROMEVI_SCRIPT_PROFILE=1` (recordings of the in-game functions
in `profiles` in the framework's home folder) are read from the environment of the PC they are set
on. No packet turns either on, and what they write is sent nowhere.

**Under Wine or Proton** (Linux, Steam Deck) none of Windows's part is enforced: Wine runs
every program as the Linux user with all of that user's rights and has no AppContainer,
restricted token, job limits or mitigations to speak of. The program then runs as a plain
process and says so in `framework.log`. What still holds is the engine's own: no request
it does not allow (no `file:`, no site that is not listed, no other page's address), no
window, popup, download, device API or system clipboard, the per-page memory cap and the
hang check. What is lost: if the engine itself is broken into (a bug in Servo, SpiderMonkey
or a GStreamer decoder), the attacker has the Linux user's files and network.

## What a game is sent of other players

- Views list the players and shared entities near its player in its routing bucket that its
  player can see, nothing farther and nothing an occluder box hides from them (`world/sight/`,
  on doubt shown). Hidden is absent: the game is told nothing it would have to filter.
- Body poses go with a view only for the players that view lists: a player it leaves out is not
  passed on.
- The roster (the answer to `POLL` and `INSPECT`) carries ids and names, never a place.
- The server's leak test (`app/tests/leaks.rs`) decodes everything a game receives (views, body
  poses, every push packet) for a player out of its view, and classifies every order by what it
  reveals in one exhaustive `match`; a new order does not compile until it is classified.

## Voice

- The microphone is read only while the player talks: while the talk key is held with the game
  in front and no page holding the keyboard, or, with the open microphone the player chose in
  the launcher, while its "OPEN MIC" sign is drawn on the picture; if the sign cannot be drawn,
  nothing is read. Nothing a server or a page sends can start it.
- What leaves the game is the speech itself, encoded; nothing is written to disk. The server
  hands it on to the players its rules say hear it, and keeps none of it.
- A server's resources may mute a speaker for a listener or change how loud they are heard;
  they cannot reach the player's devices, settings or talk key. An in-game function may do the
  same for its own game only.
- A near frame carries where its speaker is, so a speaker the game is not shown (behind a
  wall) is placed right without a stand-in; it tells only where a voice is, which the ear knows
  too.
- A relayed frame is checked before it is played (its size, its kind, its range, place and
  volume);
  a frame that fails is counted and dropped. The game keeps at most 64
  speakers and 1,024 mute or volume entries.

## Not covered

- The player's own machine against the player: there is no anti-cheat here, but a game is not
  told what its player cannot see behind the server's occluder boxes.
- The page engine's own bugs: a browser engine is a large attack surface, which is why it
  runs outside the game's process and locked down (on Windows; see Wine above).
- What other players say: their speech is played as their game sent it.

## As a mod in another game runtime

What `docs/design/ROMEVI-MOD.md` describes: the first DLL loads the framework only from a version
whose manifest is signed with a key built into it, the framework changes the title only after its
BLAKE3 and the bytes it replaces were checked, and the runtime's program only in its import slots.
What the game says of the other mods in it (`game.check`) is the player's word: the server writes it in
its log and decides nothing by it.
