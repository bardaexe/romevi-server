# ROME VI as a mod in other game runtimes

ROME VI's own launcher starts the game with ROME VI's own game client, which loads the framework
(`romevi-client.dll`) and hands it a host table. The same framework can also be loaded into another
runtime of the larp family as a mod, and then does for itself what the client did for it. The rules:

- **Started from ROME VI's launcher, nothing is different.** The client attaches the framework first
  and wins; nothing described here runs.
- **In single player the mod changes nothing.** Not one patch is placed in the game and no script
  thread starts. Only the player's own overlay is there, once a launcher answers for it. The patches come
  when the player joins a server, and pass everything on until the server let them in.
- **Online it is the only mod.** With another mod in the game it does not join, and says which.
- **No other mod's file is ever changed, moved or deleted.**

A run started into a server (`ROMEVI_SERVER`) joins only with its saves inside ROME VI's home
(`LARP_DATA_DIR`). A run in single player has the player's own story in its save folder: it joins in the
running game, with every write to a story held back ("Joining from single player"). Coming back to single
player is a restart.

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

## The build for Vice Mods

A site that brings new versions itself, and allows no program that updates itself beside it, gets another
build of the same source (`scripts/vice-mods-package.py`, `.github/workflows/mod.yml`). What it is, is
decided when it is compiled: without the feature `updater` neither `romevi-mod` nor the launcher
(romevi-client `docs/ROMEVI-MOD.md`) has the code that looks for, downloads, replaces or repairs ROME VI.
The packing script refuses a program that still holds a trace of it.

```text
vicemod.json, README.md, CHANGELOG.md, LICENSE, icon.png
native\romevi.dll
native\romevi\<version>\framework\...
native\romevi\<version>\launcher\romevi.exe
native\romevi\<version>\mods\romevi.dll       the same DLL, for a start into a server
native\romevi\<version>\SHA256SUMS
```

- What lies in `native` goes into `vicemods\plugins\<owner>\<slug>` with their app, where their loader
  loads the DLL by its export `vm6_mod_query` (`src/vice_mods.rs`), or by hand into a runtime's `mods` folder.
- The DLL is built last: the version and the SHA-256 of `SHA256SUMS` are compiled into it
  (`ROMEVI_PACKED`, `src/packaged.rs`). It loads that version alone, with every file as listed. The framework
  passes the list's SHA-256 to the launcher (`social --game <pid> --list <sha256>`).
- An open launcher of the usual kind does not know a packed version: the player is asked to close it.
- When two `romevi.dll` are in one game, the first runs and the other stays idle.
- Logs and data stay in `%LOCALAPPDATA%\ROME VI\mod`; nothing is written into the package's folders.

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

**Pages in the world.** What the game drew nearer hides them, by a copy of the game's own depth
(`compose/depth/`). It follows two methods of the graphics device, `Barrier` of the command lists and
`ExecuteCommandLists` of the queues, from the first page in the world on, so it needs nothing of the
runtime but that it takes the game's depth in and out of drawing with enhanced barriers (VODKA and the
runtimes of its family do). A command list that is
open has a table of methods of its own, in the list itself, which D3D12Core fills when it is first
opened: so the methods are followed in every table of D3D12Core that names them and, at each
submission, in the submitted lists' own (`depth/tables.rs`). Without such barriers the pages are drawn
over the picture and the log says so, with what was heard.

They are drawn into the game's own picture, under its HUD (`compose/scene/`), by the same two methods.
After upscaling, exposure and colouring the game has the world at the size of the screen in one
R10G10B10A2 render target, begun anew every frame (from the undefined layout) and given to be read at the
end of a list; later lists lay the HUD over it or into a picture of its own. A command list of ours is
submitted right after that list, between two of the game's: nothing is put into the game's own lists. The
picture is display-referred there, so a page has its own colours whatever the exposure is; one step
earlier, in the light before exposure, a page's white would have to follow the time of day. The page is
in no motion vectors, and is not in the picture the game blurs behind its menus. Where the picture is not
found for 120 presents in which the world is drawn, the pages are drawn over the finished one, HUD and
all, and the log says so; ROME VI's own runtime can then still call `romevi_present_world_v1` before it
lays the HUD over.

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
and nothing more. VIper is told apart by its content: its loader file (`viper_asi.dll` in a mods folder,
or `xinput1_4.dll` or `version.dll` beside the program) is small and names `viper_core_start`. It is no
finding when the game has VIper's own switch (`VIPER_OFF`) and no `viper_core*.dll` is loaded; a core that
is loaded is a finding whatever the switch says. After a join the server hears the runtime and its build (`game.check`), which it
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
- **VIper.** `self-check` names in `viper` those of the `loaders` that are VIper's. A start into a server
  always sets `VIPER_OFF=1`, with which VIper's file loads nothing; the start back to single player does not,
  so VIper is there again. VIper cannot load ROME VI: it takes no DLL with an entry point, and its mods first
  run when the title has long started.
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

## Joining from single player

In the running game, without a restart (`frame/switch/entering`). **Built and unit-tested; what of it was
seen in the game is said at the end of this section.**

**What each change of the game's code needs.** `attach/parts.rs` is the list; nothing is placed but through
it and the frame driver.

| Part | Kind of change | In the running game |
| --- | --- | --- |
| Saves: the three starts of a story save | calls replaced | placed first, and read back |
| Saves: the queue of the storage jobs (`+0x1BFA970`) | a function's entry | placed for this join alone, a second lock |
| Crash guards | code replaced by a jump | placed. Ten of them replace a call too: a thread inside that call would come back into the new bytes, so the stacks are looked through for it |
| The shared clock, the HUD's render phase, body poses, the phone model, the pause menu, the phone, the screens of props | functions' entries, two table entries | placed; each passes everything on until a server says otherwise |
| Script starts, unlocks, weapon drops, fuel, reduced damage, shot cameras, settings rows, `GET_CLOSEST_VEHICLE`, the phone's events, the game hooks | calls replaced | placed; the same |
| The frame driver | a call replaced | placed last |
| The held loading screen | two calls replaced | not placed: nothing of the game's takes the screen down here. The join raises it again itself ([below](#the-way-over-the-sky)) |
| Text in the game's fonts | a function's entry | not placed: the game opened its fonts long ago. A server that uses it asks for a restart |
| The key prompts | a data pointer and an entry | not placed: the game hands its icon movie over once, as it starts. The runtime's own prompts stay |
| Pages, input, the overlay | the runtime's and Windows' interfaces | there since the start, passing everything on |

**How a patch is placed while the game runs** (`romevi_game::guards::live`, `patch`): the new code is written
to memory of its own first. Then every other thread of the process is stopped; if one of them is inside the
bytes, or would come back into them, all go on and it is tried again a millisecond later, up to 50 times.
The bytes are compared once more, written, and the threads go on. Nothing is allocated and no lock taken in
between.

**What cannot be done in the running game**, so that the join is a restart: other mods that are loaded; an
asset of the game's own that a server replaces and the game holds already; switches a runtime reads once at
its start (a runtime's own Discord presence stays too); a mission under way; a story that is still loading; a
game in which a part could not be placed once; a server with something a game takes in only while it starts.
The server says the last on the launcher's lease (`needs_start`, `world/wishes.rs`): `type-files`, more than
1,000 archetype files, as the game sizes its table of them while it starts and about 1,200 places are left in
a story; `screen-text`, a script that names `ScreenText`, as the fonts are read when the game opens them. The
game says that it was started into single player (`started_alone`), and the launcher asks for the restart in
its window before the join.

**The player's story.** The save folder is the player's own, so before anything of the story is touched
(`romevi_game::saves::proven`):

1. the three calls that start a story save read back as replaced;
2. the one queue every storage job goes through turns the kinds 0xB (the pause menu's save), 0xC (a script's)
   and 0x10 (the game's own) away, as if it were full, whoever puts them in. Every other job passes: the
   player's settings are saved as always;
3. none of these three jobs waits or runs, and no story is being loaded.

All three are asked again in the frame the server let the player in, right before the story ends. The game
keeps them until it closes. Which kinds of job came is told in `framework.log` (`saves: ... of kind ...`).

**The stages.** Each is told in `framework.log` with its time (`join in place: <stage> done (<ms>)`).

| Stage | What | When it fails |
| --- | --- | --- |
| before | On the launcher's line: the plain cover hides the whole picture at once and the game gets no input, ROME VI's own overlay closes, the game's pause menu, its map and its settings are closed (`ui/pause/close.rs`; after 4 s the player is asked to, 30 s in all), the parts are placed | The story goes on; a restart into the server, or, with a menu that stays open, the player reads why |
| ready | The framework's script thread runs; the player has been in control for half a second: no scene, mission, menu or loading. A death, a short scene and a menu opened meanwhile are waited out behind the cover, 60 s; after 2 s a card says for what, with Cancel. `framework.log` has it too (`in the way: ...`) | The story goes on, the player reads why; no restart |
| cover | The player and their car are held still; the camera goes up behind the cover, and the game's loading screen takes the cover's place once it is up; the saves are proven | The story goes on; a restart |
| join | The session; the server lets the player in (a queue is waited for) | The story goes on, the player reads the server's reason; no restart |
| story | **From here on the story is over.** Its scripts are asked to leave and ended (free roam), the player's ped and the screen are made plain, and the weapons they carry are taken with their rounds. The player is parked: out of sight, and where they are is not sent, until the server places them (`world/spawn/parked.rs`) | A restart into the server |
| arrive | The look, the spawn, the ground (with a held spawn: the page of the resource); the camera comes down | A restart into the server |

The game hooks, whose policy withholds damage as soon as it is set, are placed switched off and turned on in
the stage `story`.

While the story still runs its scripts start as they like, and its holds on places are not touched
(`romevi_game::story::left_alone`). When it goes on after all, its saves go through again, the framework's
script thread ends and its frame rests.

The launcher hears `covered`, `left`, `cleared`, `joining`, `done`, and `failed` (it restarts the game) or
`refused` (the player is in their story and reads why). Before, on each `switch` poll, it hears whether the
game can (`in_place`) and why not: `off`, `mods`, `mission`, `scene`, `starting`, `saves-folder`, `game`.

Its loading screen (`+0x7453ED0`) and a cutscene (`+0x8002EDC`) speak against it too, read from memory: on
2026-12-30 a join began with the player and the story's script there and the loading screen still up, and the
player watched the opening's scene for 20 seconds before the join went on.

A join by a restart has the same cover from the order on, with the same words, until the game ends; the game
that starts then has its line under the loading screen.

It says that it can only once nothing has spoken against it for ten seconds: while a story
comes up, its signs change from one second to the next. Every change of them is in `framework.log`
(`join in place: the game says ...`).

`ROMEVI_JOIN_IN_PLACE=0`, a development switch, always takes the restart.

**What of a running story differs from a start into a server:** the story's scripts are more than the
opening's; its marks on the map, its people and cars may still be there when its scripts have left; a
weapon without ammunition that the player carries stays with them (it may be no weapon at all); the time and the
weather are the story's until the server's come; the places it unlocked are open.

**Seen in the game** on 2026-12-27, in an unmodified VODKA: a join from a running story, some minutes on the
server with a death, the server's order to leave, and the game closed. The story's save files (15, by path, size, time
and checksum) were the same after the join, after leaving and after closing. A save the server's scripts, the
pause menu or a native asked for was refused. Placing the parts took 38 seconds under the cover, the join after
it 8.

**Still to be seen**, in this order: no mark, person or script of the story
left on the server; the phone's apps and the pause menu's pages there; a join refused by the server, and one
from a scene, that go back to the story, which then saves again; a second join in the same run; a join in a
mission that asks for the restart; no story weapon or round on the server.

### The way over the sky

A switch between servers and a leave look the same (`world/sky/`), and so does a join in the running game but
for its start, which is behind the plain cover: the camera
pulls out from the player into the sky, the game's own loading screen is up for as long as the work takes,
and the camera comes down where the player stands then. Both are the game's:

- **The camera** is the one of its character switch (`_START_PLAYER_SWITCH_LONG`), started without a place
  to come down to, so that it waits in the sky (state 6). The spawn gives it the place
  (`_SET_SWITCH_TARGET_POS_AND_HEADING`), and it comes down (`_CLEAR_HALT_DESCENT`) once the game says that
  the place is loaded.
- **The loading screen** comes with a fade out that asks for it (`_INITIATE_SCREEN_FADE_OUT`, its flag
  `+0x28`) and goes with the fade's end: the game does the same between its own chapters. Its pictures,
  their movement and its sounds are the player's own game's. One small line at the bottom says what goes on.
- Should the loading screen not come within 4 seconds, a plain cover in the colours of dusk stands in for it, with a warning
  in `framework.log`. Every step is told there (`sky: ...`).

A game that starts on a server (the launcher's own start of it) shows the second half alone. The loading
screen it started with stays up until the story is over, the look is made and the player stands at their
spawn, or a resource holds that (`frame/join_hold/`). Then the way's own loading screen goes up over
it at once, the first one ends (`SHUTDOWN_LOADING_SCREEN`), and the same camera goes up under it. (A fade
out brings the loading screen only if the game faded in since the last one, seen in its code at `+0x2B1CC23`.
A game that just started never did, so the way fades in for the few frames between, too slowly to be seen.) The
change-over (`sky::arrive`) is there because the game sets its exposure only once the first one is gone:
the picture would be white for two seconds. Once the camera is above, the place below is loaded and the
exposure had its time, the loading screen goes and the camera comes down. The framework's pages and the player's keys are back when it is there.

With a held spawn the loading screen goes once a page has the focus or a resource's camera shows, 15 seconds
later at the latest (`frame/join_hold/rule.rs`, `Shows`; the log says which ended it). Pages without the
focus, as a chat, do not count. The page lies over the camera's view from the sky. A camera of the
resource's own (`RENDER_SCRIPT_CAMS`) ends ours. When the hold ends and the player stands at their spawn,
the camera comes down.

A failure before the stage `story` brings the camera down onto the player where they were, and they read
why. For a leave the camera and the loading screen come first; then the game starts anew.

**In a resource's hands** (`LoadingScreen`, `SkyCamera`; `docs/design/SCRIPT-API.md`, 3.51). The loading screen
and the camera are held apart from each other and from the spawn. The loading screen is the same fade. The camera
is a script camera of ours, made when a resource first asks; it starts from what is on the screen, so it takes
over from the switch camera or from the player's own, and ends in an ease to the player's own. While it is
up the player is parked. A page with the focus shows over it once the loading screen is gone. What a resource
holds ends with the session and with the next way over the sky.

**Still to be seen in the game**, none of it was yet. With a small test resource, and `framework.log` open
(every step is a `sky: ...` line):

1. A join with no resource that asks: exactly as before.
2. On joining, `player.SkyCamera:Rise` with a place, then `player.LoadingScreen:Hide`: the loading screen goes, the camera is
   above that place without a jump or a black frame, a page with the focus takes the mouse. After
   half a minute `player:Spawn` somewhere else: the camera moves there, comes down once the ground is there, and
   ends in the player's view. The first start of the game and a join from single player, both.
3. In play: `Rise`, `MoveTo` 3 km away, `Land` at a place. The picture is upright at 90 degrees, heading 90 has
   west at the top, the map below is loaded, and height and angle look as asked.
4. A second player watches: the first is gone while above, unhurt, and back at the landing. In a car: out of it.
5. `player.LoadingScreen:Show` with a text, a teleport, `Hide`: the pictures, the line, no page over it.
6. The resource stopped while it holds both, and a `limit` of 5 seconds: the player is back in play each time,
   with a line on the console.
7. A leave and a switch of servers while it is up: nothing of it stays (frozen, invisible, a line).
8. An older mod on the same server: joins as before, and the calls reject with `unsupported`.

## Leaving a server

The launcher's answer to the `switch` poll may be `leave`. With `way: restart` the cover goes up
("Restarting into single player"), the launcher hears `covered`, closes the game and starts it without a
server (`frame/switch/leaving.rs`). If it does not within 30 seconds, or is gone, the game closes and
says so. `leave_in_place` is false: going back in the running game is not built. In single player the
framework is idle and keeps the poll, so that a server can be joined from there, by a restart too.

Why going back in the same run is not built (read in the game's code, 2026-12-28). The story cannot simply go
on: its scripts were ended, so only loading a save brings it back. The game can load one while it runs, but
nothing starts that but the state machine of its own save and load screen, which waits for the screen's
answers at each step; no script function does. What follows is a whole new session: the world, its scripts,
the framework's own among them, and what a server had added go under it. The story saves are held back for as
long as anything of the server is in the game, and could only be let through again at the one right moment
after the load; a moment too early, and a save holds the server's world. The restart has none of these
risks, and brings the player to the same place: their last save.
