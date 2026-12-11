# ROME VI framework

The in-game half of ROME VI (Rage Online Modding Engine VI): the DLL the game runtime loads to put players online. It replaces
the prebuilt `leonida-client.dll` and `leonida-companion.exe` that used to ship without source.
Every file the launcher installs is now built from source in these repositories.

| Crate | Builds | What it does |
| --- | --- | --- |
| `crates/client` | `leonida_client.dll`, shipped as `leonida-client.dll` | Attaches to the runtime, talks to the launcher, joins the server, runs client Lua, draws the in-game UI. |

The session protocol, the client Lua runtime (`leonida-lua.dll`, from `darner-script-plugin`) and
voice are shared with the dedicated server and built from
[leonidamp-server](https://github.com/bardaexe/leonidamp-server), which must be checked out beside
this repository:

```text
lenoidamp/
  leonidamp-framework/   this repository
  leonidamp-server/      session protocol, Lua runtime, voice, dedicated server
```

## How a game session starts

1. The player picks a server in the launcher.
2. The launcher starts the game with the runtime, this DLL (`LEONIDA_CLIENT_DLL`), the server
   (`LEONIDA_SERVER`) and a private pipe back to itself (`LEONIDA_LAUNCHER_PIPE`,
   `LEONIDA_LAUNCHER_SECRET`).
3. The runtime calls `leonida_attach_host_v1` before the game starts. The DLL checks it knows this
   game build, then registers its hooks.
4. The DLL asks the launcher to join the server. The launcher signs the player in and opens the
   server's presence lease; the DLL joins with the ticket and lease it gets back.
5. While playing, the DLL pings the launcher every second. When the launcher closes, the player
   leaves the server: online play needs the launcher open.

There is no single player and no in-game server browser: the game only ever starts into a server.

## Build and test

```powershell
cargo test --workspace
cargo build --release -p leonidamp-client
```

The release build writes `target/release/leonida_client.dll`.
