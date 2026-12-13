---
name: romevi-resources
description: Write, fix or explain a ROME VI resource (manifest.lua, server Lua, in-game functions, pages, natives) or a ROME VI server.cfg, using the ROME VI docs MCP server for every name you use. Use when working on ROME VI scripts or server configuration, or when asked how something works in ROME VI. For porting a FiveM resource, use port-fivem-resource.
---

# ROME VI resources and servers

ROME VI is a GTA VI multiplayer platform. It looks like FiveM, but a resource has no client
script: the server script decides everything and tells each player's game what to run. Most
FiveM habits are wrong here. Look things up instead of recalling them.

## Look everything up in the docs MCP

The `romevi` MCP server (`https://api.romevi.net/mcp`) holds the guides and the reference that
is generated from the server's code. Use it before writing a name:

| You need | Tool |
|---|---|
| How something works, a guide | `search_docs`, then `get_page` |
| A Lua function, event, server.cfg command or setting, manifest key, ACE | `get_reference` with `ref:<kind>/<name>`, or `list_reference(kind)` |
| A native: does it exist, its parameters, an example | `search_natives`, `get_native` |
| A vehicle, weapon, ped or object name and its key | `get_catalog` |

If the MCP is not connected, ask the user to add it
(`claude mcp add --transport http romevi https://api.romevi.net/mcp`) or read the same pages at
`https://portal.romevi.net/docs`. In a server folder, `README.md` and `natives/` hold the same
reference offline.

## Rules that catch people out

- **Never invent a name.** A function, event, setting or native you cannot find in the
  reference does not exist. Say so, and offer what does.
- **Natives run in a player's game:** `InvokeNative(player, 'NAME', ...)`, or
  `AwaitNative(...)` for a result, from the server; plain globals only inside an in-game
  function. Arguments are checked before sending: use the types the reference gives.
- **Game names are GTA VI's own.** Never translate a GTA V or FiveM vehicle, weapon, object or
  animation name or hash. Models take the name or `GetModelKey(name)`; `GetHashKey` is a 32-bit
  name hash that model natives do not take.
- **Entity handles belong to one player's game.** Never pass one player's handle to another's.
- **Every server setting is a server.cfg line.** There are no command-line options for them.
- **Undo what a resource changed** in `onResourceStop` when the reference says it outlives the
  resource.
- Mark anything only the game can prove (a native's effect, an animation, a model) as "needs
  testing in the game". Don't claim it works.

## Finish with

What you wrote or changed, the names you used and where each is documented, and what needs
testing in the game.
