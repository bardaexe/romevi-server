// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// The LuaLS library made from docs/api/lua.
import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { buildLibrary, fixShadowedClasses, toEnvironment } from '../../src/luals/env';
import { EXT } from './helpers';

function sources(): Record<string, string> {
  const out: Record<string, string> = {};
  for (const f of ['server.lua', 'ingame.lua', 'natives.lua']) out[f] = fs.readFileSync(path.join(EXT, 'data', 'api', 'lua', f), 'utf8');
  return out;
}

const library = buildLibrary(sources(), { nativeUrl: 'https://docs.test/natives/{name}' });
const file = (name: string) => library.find((f) => f.name === name)!.text;

test('the library has a file per environment, each a ---@meta file', () => {
  assert.deepEqual(library.map((f) => f.name), ['romevi-server.lua', 'romevi-env-lua.lua', 'romevi-natives.lua', 'romevi-env-ingame.lua']);
  for (const f of library) assert.ok(f.text.startsWith('---@meta'), f.name);
});

test('the server keeps its globals; a class table no longer hides a global function', () => {
  const server = file('romevi-server.lua');
  assert.match(server, /^Player = \{\}$/m);
  assert.match(server, /^function Player\.Get\(/m);
  assert.doesNotMatch(server, /^_INGAME/m);
  assert.equal(fixShadowedClasses('local v = {}\nfunction v(x) end'), 'local v_class = {}\nfunction v(x) end');
});

test('in-game globals are fields of their environment; natives are classes by domain', () => {
  const natives = file('romevi-natives.lua');
  assert.ok(natives.startsWith('---@meta'));
  assert.match(natives, /^---@class romevi\.native\.domain\.Entity$/m);
  assert.match(natives, /^function Native_Entity\.GET_ENTITY_HEALTH\(entity\) end$/m);
  assert.doesNotMatch(natives, /^function [A-Z_]+\(/m);
  assert.doesNotMatch(natives, /^---\| "/m);
  assert.match(natives, /\[Reference\]\(https:\/\/docs\.test\/natives\/GET_ENTITY_HEALTH\)/);
  const ingame = file('romevi-env-ingame.lua');
  assert.match(ingame, /^---@class romevi\.env\.ingame : romevi\.env\.lua$/m);
  assert.match(ingame, /^_INGAME\.Server = \{\}$/m);
  assert.match(ingame, /^function _INGAME\.Server\.Report\(/m);
  // No global is left in an environment file: what is not a field is a local class's method.
  const locals = new Set([...ingame.matchAll(/^local ([A-Za-z_][A-Za-z0-9_]*) = \{\}$/gm)].map((m) => m[1]!));
  const stray = ingame
    .split('\n')
    .filter((l) => /^[A-Za-z]/.test(l) && !/^(local |function _|_[A-Z]+[ .=])/.test(l))
    .filter((l) => !locals.has(/^function ([A-Za-z_][A-Za-z0-9_]*)[:.]/.exec(l)?.[1] ?? ''));
  assert.deepEqual(stray, []);
});

test('the rewriting rules', () => {
  assert.equal(
    toEnvironment('---@meta x\nlocal C = {}\nfunction C:m() end\nfunction f(a) end\nT = {}\nfunction T.g() end\nA = f', 'E', 'y'),
    '---@meta y\nlocal C = {}\nfunction C:m() end\nfunction E.f(a) end\nE.T = {}\nfunction E.T.g() end\nE.A = E.f',
  );
  assert.equal(fixShadowedClasses('local v = {}\nfunction v:len() end\nfunction v(x) end'), 'local v_class = {}\nfunction v_class:len() end\nfunction v(x) end');
});
