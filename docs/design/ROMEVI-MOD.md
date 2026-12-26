# ROME VI as a mod in other game runtimes

ROME VI's own launcher starts the game with ROME VI's own game client, which loads the framework
(`romevi-client.dll`) and hands it a host table. The same framework can also be loaded into another
runtime of the larp family as a mod, and then does for itself what the client did for it. The rules:

- **Started from ROME VI's launcher, nothing is different.** The client attaches the framework first
  and wins; nothing described here runs.
- **In single player the mod changes nothing.** Not one patch is placed in the game and no script
  thread starts. Only the player's own overlay is there, once a launcher answers for it.
- **Online it is the only mod.** With another mod in the game it does not join, and says which.
- **No other mod's file is ever changed, moved or deleted.**

Joining a server from single player and coming back to it is not built yet. Today a run joins only
when it was started into a server (`ROMEVI_SERVER`) with its saves inside ROME VI's home
(`LARP_DATA_DIR`): it never writes to the player's own.

## The files

| File | Where | What |
| --- | --- | --- |
| `romevi.dll` (`crates/romevi-mod`, GPL) | the runtime's `mods` folder | The only file there, and it does not change with ROME VI's versions |
| `%LOCALAPPDATA%\ROME VI\mod\versions\<version>\` | ROME VI's home | A version: `framework\` as in the client package, and `manifest.jws` |
| `...\mod\mod.log`, `...\mod\data\framework.log` | ROME VI's home | What `romevi.dll` did, and the framework's log (`framework.1.log` to `framework.4.log`: the last game starts') |

`romevi.dll` does nothing under the loader's lock but start one thread, and hold a title that is mapped
already (below). The thread:

1. finds out which runtime it is in from what the program carries, not from its name
   (`romevi_abi::runtimes`). In a program that is of no family it knows, or in ROME VI's own client, it
   stays idle;
2. takes the newest complete version: `manifest.jws` is signed with a key built into this DLL and is
   of this version of the mod, and `romevi-client.dll` and `romevi-lua.dll` have the SHA-256 it says.
   Both are held open, read only, until they are loaded, so nothing changes them in between. A
   version that is not complete is passed over for the next older one;
3. loads the framework and calls `romevi_selfhost_v1`;
4. checks the version's other files and tells the framework (`romevi_selfhost_files_v1`), which starts
   none of its programs before.

**`romevi.dll` itself renewed.** The game holds it, so ROME VI's launcher replaces it once the game has ended.
A version carries for that `mods\romevi.dll`, the newest first DLL, and `mods\known.sha256`, the SHA-256 of
every one ever given out (lower-case hex, one a line, the new one among them); both are in the signed manifest
and `romevi.dll` ignores them. The launcher replaces only a plain file whose hash is in that list, so never
another mod's. An older `romevi.dll` loads newer versions all the same: `romevi_selfhost_v1` keeps its one
argument, where 0 says nothing.

Which version is the next one is a rule the launcher has too: both test it against the same table
(`crates/romevi-mod/tests/next-version.json`; a change goes into both repositories). When versions are
there and none may be loaded, `romevi.dll` starts `launcher\romevi.exe social --repair` of the newest
version where that program is as signed and nothing unsigned lies beside it, and waits for its exit code;
this game goes on without ROME VI.

## The first install

With no version there, or none that the program above puts right, `romevi.dll` brings one itself
(`update.rs`), on its own thread, at a priority below normal, after the title was let go:

1. **The feed.** `GET https://api.romevi.net/api/v1/downloads/mod` answers `{manifest, url}` of the newest
   version on the Release channel (`feed.rs`); 404 while there is none. Only the manifest is believed: signed
   with a built-in key, of product `mod`, `windows`, `release`, with the package's name, size (at most
   4 GiB) and SHA-256, and the files the game loads among its files.
2. **The way.** WinHTTP out of Windows' own folder, loaded only then (`http.rs`): HTTPS with Windows'
   certificates and proxy settings, no cookies, no account. A redirect is followed by hand and only to
   `api.romevi.net`, `*.romevi.net` or `*.r2.cloudflarestorage.com` over HTTPS (`address.rs`).
3. **The package** goes into `versions\downloading\package.part`, beside the manifest it belongs to
   (`fetch.rs`), never a byte more than the manifest says. A lost connection is tried again after 5, 15, 30
   and 60 seconds, begun anew when something came. A game closed in the middle leaves the part; the next
   start goes on with it when the portal still offers that very manifest, and else begins clean.
4. **Its files** are unpacked there, each checked against the manifest (`unpack.rs`). One that is missing,
   changed or not named refuses the whole package.
5. **The move** to `versions\<version>` is one rename (`install.rs`). A broken folder of the same version is
   moved away first; where the game runs from it, only its wrong files are replaced.

`update.lock` in the home is held meanwhile, as the launcher does: one program brings a version at a time.
Anything that fails leaves the home as it was, a line in `mod.log` and a short word to the player.

**An older version is never taken:** none below the newest version there whose manifest is signed, whether
its files are whole or not. A version made on this PC (channel `local`) follows no feed.

**It is used at the next start.** The framework's detour has to be on the title's entry point before the
title's thread runs it (`selfhost/family/larp/trigger.rs` refuses a title that is running), and the runtime
starts the title seconds after its mods, long before a download is over. Holding the title that long would
hold up the game. So the player reads "Restart the game once".

**Later versions** are brought by ROME VI's program beside the game. `romevi.dll` does it only when the
loaded version lacks that program or it is not as signed; then it brings the newer version, or puts the
same one right, for the next start.

**What the player sees** (`notice.rs`, `words.rs`): a small window in the upper right corner of the game's
screen that takes no focus, no key and no click, with the progress, then what to do. Windows' notifications
are not used, because Windows holds them back while a game fills the screen.

**The file itself.** `build.rs` gives it its version details without a resource compiler, and links it so that
the same source gives the same bytes on the same machine. Its version (`Cargo.toml`) is its own and rises
only when it changes. The portal hands it out by itself at
`https://api.romevi.net/api/v1/downloads/romevi.dll`, out of the newest package.

**Trying it without the portal.** A build with `ROMEVI_MOD_KEY` (this PC's public key) also takes that key,
and only such a build reads `ROMEVI_MOD_FEED`, another feed's address: in a released DLL neither the name nor
the code is there. `examples/sign.rs` packs and signs a folder as the portal gives a version out,
`examples/stand_in.rs` is the portal (slow, breaking off or leading elsewhere on request) and a program the
DLL takes for a game runtime. Use a home of its own (`ROMEVI_MOD_HOME`).

**Holding the title** (`hold.rs`). Most runtimes load mods before they map the title. larp-more-better loads
them once the title is mapped and patched and starts it right after, long before the framework could be
ready. So when the title is mapped already as `romevi.dll` is loaded, its entry point gets a jump to a
wait; the title's thread stays there until the framework has placed its own detour over it, at most 30
seconds, and then the title's own bytes go back. The mapped copy is known by the game executable's size and
link time; nothing is hashed under the loader's lock.

Without a home, a key or a complete version the game runs as if no mod were there, and `mod.log`
says why. A game the launcher started to join a server (`ROMEVI_SERVER`) does not go on into the story then: a
message says so, and the game closes (`join.rs`). The framework does the same through the launcher when it
certainly does not start (`selfhost/unjoined.rs`): no detour could be placed, attaching failed, or the title
runs and went past an overwritten detour. No time limit decides it: from the mapping to the start it took 10
to 45 seconds in 23 starts, and 358 on a loaded PC. A released `romevi.dll` carries the launcher's release keys: both repositories test theirs
against one list (`release_keys` in `next-version.json`). `package-local.ps1 -Mod` in the runtime's repository makes a package for this PC: a key of its
own, a `romevi.dll` that takes that key too, and a version signed with it.

## The runtimes

**One description per runtime:** a file in `crates/romevi-abi/runtimes/`, read by the mod and the
framework (`romevi_abi::runtimes` says what each key means). It has the runtime's name, the text its
program is known by, how the title's mapped copy is named, its folders, variables, settings file and
log, its menu key, the modules it loads itself, and a row for each release that was read, with its
switches and whether it goes on without a mod that does not load. A build that is not listed runs with
the newest row, and the log says so. Forks share their program's name, so each is known by a text only it
carries (`mark`); the one description without a mark takes every other program that maps the title as the
family does. Whatever the runtime, a place in the game is only patched where its bytes are as expected;
what is off for that reason is in the log, and the player reads it once on a server
(`platform/parts_off.rs`). A switch counts only when the program itself names it.

**One folder of code per family:** `romevi-client/src/selfhost/family/`, behind the trait `Family`: how
the title is found and when the framework attaches, where frames and input come by, which folders mods
were loaded from. A runtime of the family `larp` is a description alone; another family is a folder
beside it, plus the vehicle rows of the key prompts (`romevi-prompts`, `rules`) if it maps the keys
differently.

Nothing else names a runtime: `crates/romevi-abi/tests/no_runtime_names.rs` fails when it does. A
description of a runtime that does not exist (`tests/stand-in.toml`) keeps the reading of them general.

| | VODKA 0.7.3, 0.9.2 | VIctory Bogdy 2.7.0 | larp-more-better 0.8.1 | LarpCity ("CNF Build") 1.3.1 | any other fork |
| --- | --- | --- | --- | --- | --- |
| Program | `vodka.exe` | `victory-amd.exe`, `bogdy.exe` | `bin\larp.exe`, `bin\larp-znver5.exe` | `larp.exe` | `larp.exe` |
| Known by | `VODKA-BUILD-ID:` | `BOGDY-BUILD-ID:` | its switch `LARP_PLUGIN_HOST` | a text of its log's header | its title's copy alone |
| Switches begin | `LARP_` | `BOGDY_` | `LARP_` | `LARP_` | `LARP_` |
| Title's copy | `larp-image-` | `bogdy-image-` | `larp-image-` | `larp-image-` | `larp-image-` |
| Mods folders | `LARP_MODS_DIR`, `mods\` beside the program | `BOGDY_MODS_DIR`, `mods\` beside the program | `mods\` above and beside the program, `%LOCALAPPDATA%\larp\mods` | as larp-more-better | as larp-more-better |
| One folder alone | 0.9.2: `LARP_MODS_DIR_ONLY=1` | no | no | no | no |
| Mods load | before the title is mapped | before the title is mapped | after it is mapped and patched | before the title is mapped | either |
| Data beside the program | yes | yes | no | no | no |
| Its menu | F10 | F10 | F10 | F10 | F10 |

All of them start the title on `title-main`, and none uses Home. The original CNF larp (v2026.12.05, which
LarpCity began from) has no mod loader: nothing of ours gets into it by a folder.

Of the places ROME VI hooks, two are also hooked by a runtime: the movie address pointer and the class
lookup of the key prompts (ours is chained in front), and the function that runs a render phase
(`+0x43C3890`), which VIctory Bogdy can hook: then the server's own death screen is off.

Both VODKA releases load every `.dll` and `.asi` of `LARP_MODS_DIR`, then of `mods\` beside the program,
before they read their switches and before they map the title; so a mod may still set a switch of its
own process. 0.9.2 has `LARP_MODS_DIR_ONLY=1`, which leaves the program's own `mods\` out.

## Hosting itself (`romevi-client/src/selfhost`)

1. The game executable, the argument after `run`, is read for its BLAKE3, entry point, size, link time
   and the slot of its GameInput import: the runtime maps a copy whose header has these cleared. A
   thread of its own reads it and calls nothing that needs the loader's lock, because step 4 waits
   for it under that lock.
2. Windows tells the framework of every DLL loaded from now on (`LdrRegisterDllNotification`).
3. DXGI's swap chain creation (four slots of the factory's method table) and the program's input
   imports are taken over. Neither does anything until something of ROME VI's shows.
4. When the runtime maps `larp-image-<first 16 hex digits of the BLAKE3>.dll`, the framework checks
   that it is the supported build and this executable's copy, and places a one-shot detour on the
   entry point. When the copy was mapped before the framework was ready (its first load after an update
   can take seconds), the detour is still placed, unless the title's thread is there already.
5. The detour fires once on `title-main`, after the runtime's own patches and before the title's first
   instruction. It takes itself back, fills the host table (`host.rs`: checked reads, and hooks
   through `romevi_game::callhook`, only while attaching) and attaches as with ROME VI's own client.

If the detour has not fired a minute after the mapping, the log says whether it is still in place.

**Drawing.** `Present` and `Present1` of the real swap chain, before the original. With nothing of
ROME VI's to show, nothing is recorded (`pages::compose::wanted`). Else one command list of the
framework's own on the chain's queue draws as `romevi_present_v1` does. No presented frame is left
without it because the graphics card is behind (`selfhost/ring.rs`): there are as many lists as frames
on their way, up to eight, and only then is the oldest waited for. A generator's frames come through
the same `Present`, from its own thread, and are drawn on one by one after they were generated, so a
generated frame carries the pages too and is never made from a picture with them. Once a minute at
most, for the overlay and for the pages, the log says how many frames were presented with them and
without them, how many new pictures came, and how old the one shown was while something moved
(`... presented frames`, `compose/tally.rs`). `ResizeBuffers` waits for our lists; nothing of ours is
let go before the fence behind it has passed (`selfhost/ring.rs`). `SetColorSpace1` says when
the output is HDR10; the paper white is the runtime's (`LARP_HDR_PAPER_WHITE`, else `hdr_paper_white`
in its `settings.ini`, else 150 nits).

**How smooth pages are.** A page's picture is made in another process, and a page that moves is as
smooth as the game when every presented frame shows it one even step further. So the engine's frames
start with the frames the game presents, whoever makes those: while something on a page moves its host
sets `frames_wanted` in the picture's memory, and the framework says `frame` at every present
(`Input::Frame`, `ToHost::Frame`). `romevi_nui::pace` decides which begin a picture: each one up to the
limit (144, or a little more, for the overlay and a page with the focus; 60 for a page that is only
looked at; 30 while nothing shows), else every second or third. The game goes first: when it leaves no
processor idle, or the host's loop or the graphics card is behind, the host makes a picture with every
second frame, then every third, and more again after a quiet while with room to spare. It does not go
under 60 a second only because the processor is full, unless the page costs most of a processor by
itself (a long list scrolled in Home does), nor under 30 at all. The steps are whole frames
(120, 60, 40), as anything between would be uneven. What moves is about two presented frames old. A page
on which nothing moves asks for nothing, and its host's loop sleeps. The graphics card sends the picture
by itself while the loop goes on, and the framework copies only the part of a picture that changed
(`Shared::changed_since`). A change that is no animation is drawn by the engine 50 times a second at
most, so for a moment after input `assets/smooth.js` makes it one; the same file scrolls the wheel's
notches over several frames. The pointer is Windows' own: no picture carries it.

Pages do not go through frame generation, for four reasons. A generator interpolates between two finished
frames, so a page would be shown a whole frame of the game later than now. It moves pixels by the
game's depth and motion vectors, which know nothing of a page: text over a moving street smears. Each
runtime has its own generators, or none. And a page can simply be drawn for the generated frames too,
which gives them a true picture and not a guessed one.

**Input.** Two layers, both passing everything on while nothing of ROME VI's has the input:

- the title's own `GameInputCreate` import gives it a wrapper, whose readings are idle while a page or
  the overlay has the keyboard, and whose mouse rests while one has the mouse;
- the game window's procedure, and the program's imports of `GetAsyncKeyState`, `GetRawInputData`,
  `GetRawInputBuffer`, `ClipCursor`, `SetCursorPos`, `SetCursor` and `SetWindowLongPtrW`. Releases
  always pass, so nothing stays held; so do Alt+F4 and closing the window. The runtime's F10 is kept
  from it while something of ROME VI's has the focus.

The pad for the overlay is
the one the title reads, taken in the GameInput wrapper before anything of it is hidden. The runtime
makes a pad of keys and mouse too, so while one of those is down and the runtime hears it, the overlay
gets no pad.

**The game's own screens** (`native_ui`): a menu, a pause, a shop or the weapon and radio wheel, read
from the title (`romevi_game::ui::open_screens`). The map counts as a menu: to tell it apart takes a hook
on a function that a runtime may have hooked itself. The runtime's own menu is not read.

**What else is in the game** (`platform/self_check.rs`). At attach: the files in the folders the
runtime loads mods from, proxy DLLs, `.asi` files and ViceHook beside the program, plugin folders,
VISE's files, and the loaded modules. Files turned off (`.off`, `.disabled`) do not count, nor do
DXVK's and vkd3d-proton's DLLs under Wine. A finding keeps the game from joining; the player reads the
names, and the launcher hears them (`self-check`). A loaded module nobody knows is written in the log
and nothing more. After a join the server hears the runtime and its build (`game.check`), which it
writes in its log. All of it is the player's word and proves nothing.

**The launcher's link** is the same pipe. Under Proton or Wine it may be a loopback address
(`ROMEVI_LAUNCHER_PIPE=tcp:127.0.0.1:<port>`; any other address is refused): each line carries an
HMAC under the launcher's secret and a number that only goes up, so another program of the PC can
connect and say nothing.

**Faults.** The runtime emulates some of the title's instructions in its own exception handlers. The
framework's handlers are registered last in line, after those, so an instruction the runtime
emulates never stops in them.

## Not seen in the game yet

Everything above was built and unit-tested only. To see, in this order: `mod.log` and
`framework.log` say the framework hosts itself and the detour fired once on `title-main`; an hour of
single player with it is as without it; the overlay draws and takes the input, with frame generation
off and on, in SDR and HDR, after a resize and Alt+Enter; no key or button is stuck after it closes; a
run started into a server joins, and pages work.

## A launcher for the game

In single player the framework needs a ROME VI launcher for the player's overlay and for joining
(`selfhost/companion`; the launcher's side is romevi-client `docs/ROMEVI-MOD.md`). A game that ROME VI's
launcher started has its link already. Any other asks on the pipe of the Windows user
(`\\.\pipe\romevi-launcher-<SID>`): an open launcher answers; without one, ROME VI's own program is
started once (`romevi.exe social --game <pid>`) and asked for a minute, then an open launcher is looked
for every 30 seconds. Nothing of the game waits for it. The
overlay's key works meanwhile: a press starts a launcher at once, and the overlay's place comes down and
says what it waits for or why it cannot open. When the launcher of the link is closed, the game asks for another the same way, but then
starts one only when the player presses the key.

- **The line** says the version, the runtime with the names of its switches, its mods folders and
  settings file, and how the game was started: the command line, the folder and the environment as they
  were before the framework set anything. It is never logged.
- **Who hears it.** Any user of the PC could make a pipe of that name first. The line is sent only when
  the program at the other end runs as the same user, and that program may not act as the game.
- **Which launcher is too old.** One below a fixed version (`companion/older.rs`, `LEAST`) gets no line,
  and the player reads which one to close. The number is raised only when the contract needs it, and set by
  the release that publishes such a launcher.
- **Which program is started.** Only `launcher\romevi.exe` of the version the framework was loaded from,
  when the version's signed manifest lists it. `romevi.dll` tells the framework what is signed
  (`romevi_selfhost_signed_v1`); the file is hashed right before the start and held until it runs, and
  an unsigned file beside it stops the start. No setting, variable or registry key names a place for it.
- **It outlives the game** (`companion/job.rs`), as it closes the game to start it again on a server. A
  launcher may hold the game in a Windows job that ends everything in it once the game closed (the job's
  own setting, `KILL_ON_JOB_CLOSE`) and lets nothing out. Then the program is started as a child of the
  nearest process above the game that is outside the job, the player's launcher, if that runs as the same
  user with the same rights. A job without that setting is stayed in: its launcher may follow the game by
  it. When the way out fails the program starts inside, sees that itself, and refuses a join with the
  reason, before anything is closed.
- **Discord.** The game says nothing to Discord; the launcher that answers it does, on a server alone. A
  runtime that shows a presence of its own (VIctory Bogdy) has its switch for that in the line
  (`presence_off`), which the launcher sets for a start into a server. When the player presses a friend's Join
  in Discord, the `open` number of the launcher's `social` answer grows and the overlay opens once.
- **The player's settings.** `carry` names the title's settings file and settings container of the data folder
  in use, which the launcher copies into a server's empty one; the story save is never named.
- **The overlay's host is started early.** Loading `romevi-nui.exe` takes seconds on a processor that the
  runtime's shader compilers fill, so the game asks for the host (`start`) as soon as it draws, on a PC with
  16 GB or more, and again when it is gone (at most four times in a game run). A small program
  (`romevi-nui-start.exe`) makes its sandbox. The overlay plays no sound or video, so its host leaves
  GStreamer out: listing its plugins took 4 to 17 seconds the first time a version ran. It stays until the game ends and rests while it is closed.
- **From the press to the page.** The overlay slides down at the press. Until the page has drawn, the
  framework draws its place (`pages/social/opening.rs`: `State`, `Why`) and has the player's input: Escape
  closes, and after a failure Enter tries again. A host that runs is waited for five minutes, one that
  does not come two. The page then fades in. `framework.log` says how long each opening took, the
  launcher's log which steps the host's start had.
- **Full or compact.** The page says which (`/host/compact`), each picture says what it is of
  (`PICTURE_OPEN`, `PICTURE_COMPACT`, `PICTURE_CLOSED`), and `romevi_nui::social::frame::place` says where
  it lies. Input beside the compact one is nobody's.
- **What else is in the game** (`self-check`) is told as soon as the link is there, and again when it
  changes; it is looked at every 10 seconds.
- A title that starts itself again keeps its link's secret (`ROMEVI_KEPT_LINK`) and says it when it asks.

## Leaving a server

The launcher's answer to the `switch` poll may be `leave`. With `way: restart` the cover goes up
("Restarting into single player"), the launcher hears `covered`, closes the game and starts it without a
server (`frame/switch/leaving.rs`). If it does not within 30 seconds, or is gone, the game closes and
says so. `leave_in_place` is false: going back in the running game is not built. In single player the
framework is idle and keeps the poll, so that a server can be joined from there, by a restart too.
