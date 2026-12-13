---
name: port-fivem-resource
description: Port a FiveM resource (fxmanifest.lua, client and server Lua, NUI) to ROME VI, where resources run on the server only and the server tells each player's game what to do. Use when asked to port, convert or migrate a FiveM, ESX, QBCore or ox resource to ROME VI, or to fix a ROME VI resource that is refused for having client scripts.
---

# Port a FiveM resource to ROME VI

ROME VI is not FiveM with another game. A ROME VI resource has no client script: its
server script decides and does everything, and tells a player's game what to run
(`InvokeNative(player, ...)`), what to show (`SendNUIMessage(player, ...)`), and, for what
must happen there every frame, which in-game function to run (Lua written in the server
script, `InGameFunction(function(...) ... end)`, run with `fn:run(player, ...)`). The server
owns the entities. Porting means moving the client script's logic to the server, not
translating it line by line.

## Before anything else

Read the porting guide in full. It is the source of truth and this file only says how to
work with it:

- in a ROME VI server folder: `docs/PORTING.md` (the functions are in `README.md`, the
  natives under `natives/`);
- in the romevi-server source: `docs/PORTING.md`, `docs/HOSTING.md`, `docs/natives/`.

The `romevi` docs MCP server (`https://api.romevi.net/mcp`: `get_native`, `search_natives`,
`get_reference`, `search_docs`, `get_catalog`) answers the same questions from the same source,
for the current release; use it when it is connected, to check every name you write.

If none of these is there, ask where the ROME VI server folder is. Do not port from
memory of FiveM.

## How to work

1. Read the whole resource: its manifest, every client script, every server script, its
   page. Write down what each client script does, sorted as the guide sorts it: decides,
   does something in the game, asks the game, shows, listens for input, loops every
   frame.
2. Work on a copy, never in place, and never inside a running server's `resources`
   folder unless the user says so.
3. If the resource has no `manifest.lua` yet and `tools/convert-fivem.py` is there, run
   it (`--dry-run` first). It writes the manifest and sets `legacy_client_scripts 'yes'`;
   it does not touch the scripts.
4. Follow the guide's checklist in order. Move one feature at a time from the client
   scripts to the server scripts; the resource keeps starting in compatibility mode in
   between. A frame loop (keys, a HUD fed from the game, disabled controls, a marker)
   becomes an in-game function; `RegisterKeyMapping`, `Preload` and `DisableControls` are
   the server's.
5. Look every native up before using it: `grep -ri "<NAME>" natives/` (or
   `docs/natives/`). GTA VI's natives are not GTA V's. If it is not there, it does not
   exist: say so, do not guess a name or a hash.
   Models, weapons, animations (and their flags) and every other game name or hash are the
   game's own: a ported resource must use GTA VI's. Nothing translates GTA V's
   (`WEAPON_PISTOL`, `adder`, `TASK_PLAY_ANIM`'s flags); replace each with GTA VI's, and
   when you do not know GTA VI's, say so and leave a clear TODO, never GTA V's.
   A model (vehicle, ped, object) is named by its name or its 64-bit key: give the name
   itself to `CreateVehicle`, `CreatePed`, `CreateObject`, `Preload` and model natives
   (`REQUEST_MODEL('name')`), or `GetModelKey('name')`, and compare
   `GetEntityModel(e) == GetModelKey('name')`. `GetHashKey` (and backtick hashes) give a
   32-bit name hash, as in FiveM: right for weapons (`WEAPONSPEC_` names), relationship
   groups and controls, but never a model key. Replace every `GetHashKey(model)` that
   reaches a model; do not try to convert a 32-bit hash into a key.
6. The port is done when the manifest has no `client_scripts` and no
   `legacy_client_scripts`, or when what is left is on the guide's "What has no place
   yet" list and you have said so.

## Rules

- What a page or a player sends is the player's word. Check it on the server (who, what
  price, how far) every time.
- An entity handle belongs to the game that gave it. Never use it for another player.
- `AwaitNative` only inside `CreateThread`, and never in a tight loop: an answer takes up
  to half a second. Every-frame work goes in an in-game function.
- An in-game function gets its values as arguments (it cannot see the server script's
  locals; the server refuses it at start, naming the variable), calls other in-game
  functions by their global names, and decides nothing: what it `Report`s is the
  player's word.
- Per-player state lives in a table by player on the server, cleared on `playerDropped`.
- Standard Lua 5.4 in a ported resource: no backtick hashes, no `+=`, no `?.`.
- Leave the page's HTML, CSS and JavaScript as they are unless they use sound, video or
  another resource's files. A page reaches no site on the web its manifest does not list
  in `ui_sites { 'https://host' }`: list the CDNs and font hosts it loads from, or ship
  those files.
- You cannot run the game. Say plainly what was not tested in game.

## Report

End with: what moved to the server; what became in-game functions; what was dropped and
why (natives GTA VI does not have, streamed assets); what still runs as a legacy client
script; what the user must test in game.
