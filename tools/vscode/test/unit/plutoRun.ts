// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Runs our own Lua (the LuaLS plugin) on Pluto in the tests, which have no other Lua. The
// extension itself never runs a script.
import createWrapper from 'libpluto/libpluto-wrapper.mjs';
import * as path from 'path';
import { EXT } from './helpers';

/** Runs `source` and gives the text it returns. */
export async function runPluto(source: string): Promise<string> {
  const factory = require('libpluto/libpluto.js') as (options: Record<string, unknown>) => Promise<unknown>;
  const mod = await factory({
    locateFile: (file: string) => path.join(EXT, 'node_modules', 'libpluto', file),
    printErr: () => undefined,
  });
  const pluto = createWrapper(mod as Parameters<typeof createWrapper>[0]);
  const state = pluto.luaL_newstate();
  pluto.luaL_openlibs(state);
  const failed = pluto.luaL_loadstring(state, source) !== 0 || pluto.lua_pcallk(state, 0, 1, 0, 0, 0) !== 0;
  const text = pluto.lua_tolstring(state, -1, 0);
  pluto.lua_close(state);
  if (failed) throw new Error(text);
  return text;
}
