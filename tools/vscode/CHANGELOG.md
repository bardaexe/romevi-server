# Changelog

## 0.1.0

The first version, on romevi-api schema 1 (protocol 15, game build 1.0.2.1).

- Lua IntelliSense through LuaLS with each kind of script's own globals: server scripts, in-game
  function bodies and legacy client scripts, from the resource's manifest.
- Checks LuaLS cannot make: server functions in in-game code, natives called directly from
  server scripts, unknown native names.
- manifest.lua: key completion and hover, file completion, and the server's checks.
- server.cfg: a language, completion with argument hints, hover, and the server's checks,
  resources and `[categories]` included.
- Natives: completion in `InvokeNative`/`AwaitNative` strings with signatures and how each name
  is known, parameter hints, hover and links to the docs.
- Snippets, and the commands New Resource, Open Docs for Symbol and Regenerate Definitions.
