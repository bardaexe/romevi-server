// The LuaLS library made from docs/api/lua.
import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { buildLibrary, fixShadowedClasses, toEnvironment } from '../../src/luals/env';
import { EXT } from './helpers';

function sources(): Record<string, string> {
  const out: Record<string, string> = {};
  for (const f of ['server.lua', 'ingame.lua', 'legacy.lua', 'natives.lua']) out[f] = fs.readFileSync(path.join(EXT, 'data', 'api', 'lua', f), 'utf8');
  return out;
}

const library = buildLibrary(sources(), { nativeUrl: 'https://docs.test/natives/{name}' });
const file = (name: string) => library.find((f) => f.name === name)!.text;

test('the library has a file per environment, each a ---@meta file', () => {
  assert.deepEqual(library.map((f) => f.name), ['romevi-server.lua', 'romevi-env-lua.lua', 'romevi-env-natives.lua', 'romevi-env-ingame.lua', 'romevi-env-legacy.lua']);
  for (const f of library) assert.ok(f.text.startsWith('---@meta'), f.name);
});

test('the server keeps its globals; a class table no longer hides a global function', () => {
  const server = file('romevi-server.lua');
  assert.match(server, /^function InGameFunction\(/m);
  assert.match(server, /^local InGameFunction_class = \{\}$/m);
  assert.match(server, /^function InGameFunction_class:run\(/m);
  assert.match(server, /^function vector3\(/m);
  assert.doesNotMatch(server, /^local vector3 = \{\}$/m);
});

test('in-game, legacy and native globals are fields of their environment', () => {
  const natives = file('romevi-env-natives.lua');
  assert.match(natives, /^---@class romevi\.env\.natives$/m);
  assert.match(natives, /^function _NATIVES\.GET_ENTITY_HEALTH\(entity\) end$/m);
  assert.match(natives, /^_NATIVES\.GetEntityHealth = _NATIVES\.GET_ENTITY_HEALTH$/m);
  assert.doesNotMatch(natives, /^function [A-Z_]+\(/m);
  assert.doesNotMatch(natives, /^---\| "/m);
  assert.match(natives, /\[Reference\]\(https:\/\/docs\.test\/natives\/GET_ENTITY_HEALTH\)/);
  const ingame = file('romevi-env-ingame.lua');
  assert.match(ingame, /^---@class romevi\.env\.ingame : romevi\.env\.natives, romevi\.env\.lua$/m);
  assert.match(ingame, /^function _INGAME\.Report\(/m);
  assert.match(ingame, /^_INGAME\.json = \{\}$/m);
  assert.match(ingame, /^function _INGAME\.json\.decode\(/m);
  const legacy = file('romevi-env-legacy.lua');
  assert.match(legacy, /^function _LEGACY\.ExecuteCommand\(/m);
  assert.match(legacy, /^_LEGACY\.source = nil$/m);
  // No global is left in an environment file.
  for (const name of ['romevi-env-ingame.lua', 'romevi-env-legacy.lua', 'romevi-env-natives.lua']) {
    const stray = file(name).split('\n').filter((l) => /^[A-Za-z]/.test(l) && !/^(local |function _|_[A-Z]+[ .=])/.test(l));
    assert.deepEqual(stray, [], name);
  }
});

test('the rewriting rules', () => {
  assert.equal(
    toEnvironment('---@meta x\nlocal C = {}\nfunction C:m() end\nfunction f(a) end\nT = {}\nfunction T.g() end\nA = f', 'E', 'y'),
    '---@meta y\nlocal C = {}\nfunction C:m() end\nfunction E.f(a) end\nE.T = {}\nfunction E.T.g() end\nE.A = E.f',
  );
  assert.equal(fixShadowedClasses('local v = {}\nfunction v:len() end\nfunction v(x) end'), 'local v_class = {}\nfunction v_class:len() end\nfunction v(x) end');
});
