# ROME VI framework

The in-game half of ROME VI: the DLL the game runtime loads to put players online. It replaces the
prebuilt client DLL and companion program that used to ship without source.

It lives in this repository because it is built from the same crates as the server: the session
protocol, the client Lua runtime and voice. One commit changes both ends, and `cargo test
--workspace` checks them together.

| Crate | Builds | What it does |
| --- | --- | --- |
| `crates/romevi-client` | `romevi_client.dll`, shipped as `romevi-client.dll` | Attaches to the runtime, talks to the launcher, joins the server, runs the server's natives and legacy client Lua, draws the in-game UI. |
| `crates/romevi-game` | library | What the framework knows about the game: the supported build, its script natives, the framework's script thread, the frame driver, the local player. |
| `crates/romevi-abi` | library | The runtime's side of the contract: the host table, registers and UI frames, byte for byte. |
| `crates/romevi-script-plugin` | `romevi-lua.dll` | The client Lua runtime. The framework loads it only when the server has a resource with `legacy_client_scripts 'yes'` (`crates/romevi-client/src/scripts.rs`). |
| `crates/romevi-nui` | `romevi-nui.exe` (feature `engine`), library | The pages (NUI) of the server's resources: a browser engine (Servo) in a program beside the game, the web server its pages load from, and the picture it shares with the game. |

`GAME.md` describes the game build and every address the framework uses; `natives.md` lists the
script natives. `tools/framework-re` holds the scripts used to study the previous, source-less DLL.

## How a game session starts

1. The player picks a server in the launcher.
2. The launcher starts the game with the runtime, this DLL (`ROMEVI_CLIENT_DLL`), the server
   (`ROMEVI_SERVER`, as `host:port`) and a private pipe back to itself (`ROMEVI_LAUNCHER_PIPE`,
   `ROMEVI_LAUNCHER_SECRET`).
3. The runtime calls `romevi_storage_context_v1` with the save scope, then `romevi_attach_host_v1`
   before the game starts. The DLL checks it knows this game build, fills in the settings the
   launcher left out and installs its frame driver.
4. Once the player is in the world, the DLL starts its own script thread and asks the launcher to
   join the server. The launcher signs the player in and opens the server's lease; the DLL joins
   with the ticket and lease it gets back.
5. Once the player is in control for 2 seconds, the DLL ends every game script but its own, every
   frame: the game's story never runs online (free roam, see GAME.md). When nothing is left to
   end, it reports free roam to the server, which only then puts the player in its world.
6. While playing, the DLL pings the launcher every 2 seconds. When the launcher closes, the player
   leaves the server: online play needs the launcher open.

There is no single player and no in-game server browser: the game only ever starts into a server.

## Natives the server runs

A server script's `InvokeNative(player, native, ...)` reaches the game as a packet
(`ToClient::Native`, the native by its hash). The session thread queues it
(`romevi-client/src/natives.rs`); the frame tick runs the queue inside the framework's script
scope, at most 256 a frame: the native is looked up in the build's table
(`romevi_session::natives`, the same file the server checked the call against), refused if the
table refuses it, its arguments laid out as the script VM lays them out (an entity and a vector
two cells each; a pointer parameter only ever a string or a buffer made here, never a number the
server sent), its handler checked to identify itself, and called. What it returned goes back
with the next `PUSH` when the server asked for an answer.

## Pages (NUI)

A resource's page (`ui_page`, see `docs/HOSTING.md`) is drawn over the game. Nothing of a page
runs in the game's process:

```text
server ── UI / BLOB (files by hash) ──────────────▶ romevi-client.dll ── page, messages, input ─▶ romevi-nui.exe
       ── STATE "+n", PULL (messages, focus, replies) ▶   (session thread)                          (Servo, one view,
       ◀─ PUSH (callbacks) ────────────────────────────                    ◀─ callbacks ──────────   a frame a resource)
                                                    romevi_nui_v1 ◀── picture (shared memory, BGRA premultiplied)
                                                         │
                                                    game runtime: draws it over the frame, gives keys and mouse
```

1. **Files.** The session thread lists the running resources every 5 seconds, asks `UI <name>` for
   each new or changed one and downloads what its cache lacks (`<home>/server-pages/<server>/`,
   every file under its BLAKE3 hash) a piece at a time between two synchronisations, so the
   player's motion never waits for a page.
2. **The host.** With the first page, the DLL starts `romevi-nui.exe` (beside the DLL, or
   `ROMEVI_NUI_HOST`), listening on a loopback socket for it and creating the shared picture. The
   host proves itself with a one-time token and ends when the game hangs up. It serves each page
   from the cache on a loopback address of its own (one origin a resource; requests with another
   `Host` are refused) and loads them as frames of one off-screen view, as FiveM does.
3. **Talk.** `SendNUIMessage` reaches the page as `postMessage`; the page's
   `fetch('https://<resource>/<name>')` is rerouted by a small script put first in every HTML
   file to the host's web server (with a token only the page knows), held there until the server
   answers, and travels as a packet (`PUSH`). Packets from the server wait in a queue the game
   empties with `PULL` when `STATE` ends with `+<count>`.
4. **Picture and input.** The runtime calls `romevi_nui_v1` on every input poll. It gets the
   newest picture when it changed (nothing when every page is transparent and none has the
   focus), and the DLL forwards the mouse and keyboard to the host while a page has the focus:
   `SetNuiFocus(player, true, false)` gives the keyboard, `true, true` the mouse as well.

**Why Servo.** Both candidates were built and given a real FiveM page (a Vue 3 menu with jQuery,
web fonts, 122 files) to render off-screen with a transparent background:

| | Servo 0.9 (`servo` crate) | CEF 158 (`cef` crate, off-screen) |
|---|---|---|
| The page | Rendered and ran the same as CEF: layout, fonts, Vue templates, messages, clicks, callbacks | Reference |
| Transparency | Yes (`shell_background_color_rgba`) | Yes |
| Ships as | One 117 MB program, nothing else | `libcef.dll` (289 MB) with paks, locales, V8 snapshot, ANGLE: about 440 MB unpacked, in several processes |
| Build | Rust only (SpiderMonkey prebuilt by `mozjs_sys`); 25 minutes clean | Downloads CEF, needs CMake and Ninja for its wrapper |
| Missing | Sound and video (no media backend in this build), some Chromium-only CSS/JS | Nothing a FiveM page uses |

Servo renders real pages well enough, is a quarter of the download and is one more Rust crate
rather than a second toolchain, so it is the engine. Everything outside `romevi-nui`'s
`main.rs` is engine-neutral (files, callbacks, messages, picture, input), so hosting CEF from
Rust instead is a change to that one file if a server's pages ever need Chromium.

The picture is read back from the engine and copied twice on the CPU (engine to shared memory,
shared memory to the runtime's texture) only when it changed. That is simple, works the same
under Proton, and costs nothing while pages are still; sharing a GPU texture with the runtime
is the next step if animated full-screen pages prove too slow.

## Build and test

```powershell
cargo test --workspace
cargo build --release -p romevi-client
```

The release build writes `target/release/romevi_client.dll`.
