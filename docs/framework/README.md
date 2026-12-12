# ROME VI framework

The in-game half of ROME VI: the DLL the game runtime loads to put players online. It replaces the
prebuilt client DLL and companion program that used to ship without source.

It lives in this repository because it is built from the same crates as the server: the session
protocol, the client Lua runtime and voice. One commit changes both ends, and `cargo test
--workspace` checks them together.

| Crate | Builds | What it does |
| --- | --- | --- |
| `crates/romevi-client` | `romevi_client.dll`, shipped as `romevi-client.dll` | Attaches to the runtime, talks to the launcher, joins the server, runs client Lua, draws the in-game UI. |
| `crates/romevi-game` | library | What the framework knows about the game: the supported build, its script natives, the framework's script thread, the frame driver, the local player. |
| `crates/romevi-abi` | library | The runtime's side of the contract: the host table, registers and UI frames, byte for byte. |
| `crates/romevi-script-plugin` | `romevi-lua.dll` | The client Lua runtime the framework loads for server scripts. |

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

## Build and test

```powershell
cargo test --workspace
cargo build --release -p romevi-client
```

The release build writes `target/release/romevi_client.dll`.
