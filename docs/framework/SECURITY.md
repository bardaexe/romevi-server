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
- run its resources' in-game functions (Lua the server script wrote) in the game;
- with `legacy_client_scripts 'yes'`, run its Lua scripts in the game.

So a server can make its own session unpleasant or pointless (kill the player, cover the
screen). The player's answer to that is to leave; the framework's job is that leaving is
always possible and that nothing outlasts the session or leaves the game's process.

## What a server cannot do

| It cannot | Because |
| --- | --- |
| Run code of its own in the game's process | Natives are called by table lookup; Lua runs in the sandbox below; pages run in another process |
| Call a native that is not registered under a name | `romevi_session::natives`: the server's request is looked up in the build's table, refused if the native has no name there or is one of the two known to crash, and its handler must identify itself in the running game (`romevi-client/src/natives.rs`, `romevi-game/src/natives.rs`) |
| Hand the game an address | Arguments are laid out by the game from typed values. A pointer parameter gets a string or a buffer the game makes; a number the server sent never becomes a pointer the framework wrote |
| Crash the game with a bad argument, in the common case | Every native call is guarded (`romevi-game/src/guard.rs`): a hardware fault inside the native ends that call with an error. See the limits below |
| Read or write the player's files, start programs, open sockets from Lua | The Lua sandbox has no `io`, `os`, `debug`, `package`, `require`, `load`, `loadfile`, `dofile`, `collectgarbage` or `string.dump`, and loads source text only, never bytecode |
| Freeze the game or exhaust its memory from Lua | 16 MiB a resource, and running out stops the thread even if the script catches the error; 100,000 instructions a run of a thread or handler, then it is stopped; 2 ms a frame for all client Lua together; string patterns are matched step by step on the same instruction budget, so no pattern can hold the game inside one call |
| Let one resource read another's state | One Lua state a resource; a page gets an origin of its own and requests under another resource's name are refused |
| Keep anything after the player leaves | Pages, queued natives, orders and Lua states are dropped when the session ends; the page cache holds files by their hash only |

### Limits of the native guard

The guard catches a native that faults: a null or wild pointer, a division by zero, an
illegal instruction. It does not catch a native that never returns, one that overflows
the stack, or one that writes through a pointer that happens to be valid and so damages
the game without faulting. A native stopped half-way does not undo what it had done: it
may leave a lock held or a structure half written, and the game may misbehave or stop
later. The guard turns the usual crash into an error; a server that wants to break the
session it runs still can.

Natives are GTA VI's own script functions, the same ones the game's own scripts call.
Which of them can reach outside the game (files, network, the shell) has not been
reviewed one by one; the two known to crash are refused, and the list of refused natives
(`deny` in `natives.tsv`) is where others go.

## What the game sends

Only these, and nothing a server did not set up:

- its player's motion, and that it reached free roam;
- the answer to a native the server ran, once, to the server that asked;
- that it carried out a spawn the server ordered (the spawn's one-time token);
- what the player did in a page: a callback the resource registered, at most 60 a second;
- what an in-game function the server ran gave back (its results, or its error), once, to
  the server that ran it, and what it reported while running (`Report`): at most 30 reports
  a second and 16 KiB each, dropped past that. A server takes a report as the player's
  word, never as a request to run something;
- with legacy client scripts: events the resource's server script registered to take from
  games (`RegisterNetEvent`), at most 20 a second, and commands the player runs.

The game does not ask for a native, a function or a file to be run. It downloads what the
server lists (a legacy resource's scripts, a page's files), each checked against its hash
and the size limits before use, and compiles the in-game functions the server defines, as
text.

## The Lua sandbox (in-game functions, legacy client scripts)

`romevi-lua.dll` is loaded when the server first sends an in-game function, and when it has
a resource with `legacy_client_scripts 'yes'` (a second instance: the two never share a
state). For each resource with Lua in the game:

- a Lua 5.4 state of its own, with `table`, `string`, `math`, `utf8` and `coroutine`;
- no `io`, `os`, `debug`, `package`, `require`, `load`, `loadfile`, `dofile`,
  `collectgarbage`, `string.dump`; code is compiled from text, bytecode is refused. An
  in-game function arrives as its source text (`fn.define`), never compiled;
- 16 MiB of memory. Running out stops the thread that did it even when the script catches
  the error (`pcall`, `xpcall`, `coroutine.resume` and `coroutine.close` hand every other
  error back, not that one); an in-game function's run then fails;
- 100,000 instructions for each run of a thread, an event handler or a script's top level,
  after which that thread is discarded (the hook yields, which `pcall` cannot hold back);
  2 ms a frame for all resources' threads together, the rest waiting for the next frame;
- `string.find`, `match`, `gmatch` and `gsub` run on a matcher of ROME VI's own
  (`romevi-script/src/pattern.rs`, Lua 5.4's, step for step) that counts each step
  against the same instruction budget: any pattern runs, none can hold the game, and one
  that would is stopped with the thread;
- natives through the same checks as the server's, by name only.

What a resource's code can reach there, and nothing else: an in-game function has natives,
the keys held (`IsKeyDown` and the like, nothing while a page has the keyboard), its
resource's page in this game (`SendNUIMessage`, `SetNuiFocus`, `RegisterNUICallback`),
`Wait`, `OnMessage` and `Report`, and the resource's other in-game functions. No events, no
files, no network, no other resource's state. A legacy script has those natives and page
functions, its events, its own files (`LoadResourceFile`) and other legacy resources'
`exports`.

## Pages

A page's HTML, CSS and JavaScript run in `romevi-nui.exe`, a separate process, never in
the game. Each resource's page is served from the hash-checked cache on a loopback
address of its own and can load only its own resource's files from there. A page talks to
its server through registered callbacks and to nothing in the game.

A page's sound and video are decoded in that process too (GStreamer, see the framework
README), from plugins in the program's own folder only: never a GStreamer installed on the
player's PC, never `GST_PLUGIN_PATH`. A broken or hostile media file can at worst end that
process, never the game. The pages' volume is set on the host's own Windows audio session
from what the game measures; a page cannot raise it.

Not settled: whether a page may reach the internet (images from a CDN, a web font, an
API). Today nothing stops it. That is a decision about players' privacy (a page can
reveal a player's address to a third party) and is the project owner's to make.

## Not covered

- The player's own machine against the player: there is no anti-cheat here.
- The page engine's own bugs: a browser engine is a large attack surface, which is why it
  runs outside the game's process.
- Voice.
