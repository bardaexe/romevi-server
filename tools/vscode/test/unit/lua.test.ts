import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { LuaAnalysis, checkLua } from '../../src/lua/analysis';
import { callAt, inGameBodies } from '../../src/lua/structure';
import { tokenAt, tokenize } from '../../src/lua/tokens';
import { manifestLists, parseManifest, scriptKind } from '../../src/manifest/parse';
import { covered, exampleResources, reference } from './helpers';

test('tokenizes strings, long strings, comments and numbers', () => {
  const text = "local a = 'x\\'y' .. [==[long]==] --[[ c ]] -- d\nb = 0x1F + 1.5e3";
  const tokens = tokenize(text);
  assert.deepEqual(tokens.map((t) => t.value), ['local', 'a', '=', "x'y", '..', 'long', 'b', '=', '0x1F', '+', '1.5e3']);
  assert.equal(tokens[3]!.kind, 'string');
  const open = tokenize("InvokeNative(p, 'GET_");
  const last = open[open.length - 1]!;
  assert.equal(last.closed, false);
  assert.equal(tokenAt(open, text.length), undefined);
  assert.equal(tokenAt(open, last.end)?.value, 'GET_');
});

test('finds in-game function bodies and the call around a position', () => {
  const text = 'local F = InGameFunction(function(a, b)\n  if a then Wait(0) end\n  X(1)\nend)\nlocal y = 1';
  const tokens = tokenize(text);
  const [body] = inGameBodies(tokens, text.length);
  assert.ok(body);
  assert.equal(text.slice(body.start, body.end).trim(), 'if a then Wait(0) end\n  X(1)');
  const call = callAt(tokenize("InvokeNative(player, 'NAME', ped, "), 34);
  assert.equal(call?.callee, 'InvokeNative');
  assert.equal(call?.argument, 3);
  assert.equal(callAt(tokenize('Citizen.InvokeNative('), 21)?.callee, 'Citizen.InvokeNative');
});

test('the shipped examples\' scripts have no problems', () => {
  for (const dir of exampleResources()) {
    const lists = manifestLists(parseManifest(fs.readFileSync(path.join(dir, 'manifest.lua'), 'utf8')));
    for (const script of [...lists.server_scripts, ...lists.shared_scripts, ...lists.client_scripts]) {
      const text = fs.readFileSync(path.join(dir, script), 'utf8');
      const analysis = new LuaAnalysis(text, scriptKind(lists, script, false));
      const findings = checkLua(analysis, reference());
      assert.deepEqual(findings.map((f) => `${f.message} (${covered(text, f)})`), [], `${path.basename(dir)}/${script}`);
    }
  }
});

test('hud-demo\'s in-game function is seen as running in the game', () => {
  const dir = exampleResources().find((d) => path.basename(d) === 'hud-demo')!;
  const text = fs.readFileSync(path.join(dir, 'server.lua'), 'utf8');
  const analysis = new LuaAnalysis(text, 'server');
  assert.equal(analysis.bodies.length, 1);
  assert.equal(analysis.sideAt(text.indexOf('PLAYER_PED_ID()')), 'ingame');
  assert.equal(analysis.sideAt(text.indexOf('Hud:run')), 'server');
});

test('natives on the server, server functions in the game, and unknown native names', () => {
  const text = [
    'local h = GET_ENTITY_HEALTH(ped)',
    'local F = InGameFunction(function()',
    '  SpawnPlayer(1, 0, 0, 0, 0)',
    '  local p = PLAYER_PED_ID()',
    '  Report({ p = p })',
    'end)',
    "InvokeNative(1, 'NOT_A_NATIVE_AT_ALL')",
    "InvokeNative(1, 'SET_ENTITY_HEALTH', ped, 200)",
    "InvokeNative(1, 'SetEntityHealth', ped, 200)",
  ].join('\n');
  const findings = checkLua(new LuaAnalysis(text, 'server'), reference());
  assert.deepEqual(findings.map((f) => [f.code, covered(text, f)]), [
    ['native-on-server', 'GET_ENTITY_HEALTH'],
    ['server-global-in-game', 'SpawnPlayer'],
    ['unknown-native', 'NOT_A_NATIVE_AT_ALL'],
  ]);
});

test('a legacy client script runs in the game', () => {
  const text = 'local ped = PLAYER_PED_ID()\nExecuteCommand("x")\nSpawnPlayer(1)\nTriggerServerEvent("e")';
  const analysis = new LuaAnalysis(text, 'legacy');
  assert.equal(analysis.sideAt(0), 'legacy');
  const findings = checkLua(analysis, reference());
  assert.deepEqual(findings.map((f) => covered(text, f)), ['SpawnPlayer']);
});

test('native strings and the arguments after them', () => {
  const text = "InvokeNative(player, 'SET_ENTITY_HEALTH', ped, ";
  const analysis = new LuaAnalysis(text, 'server');
  assert.equal(analysis.nativeStringAt(text.indexOf('SET_') + 2)?.token.value, 'SET_ENTITY_HEALTH');
  assert.equal(analysis.nativeStringAt(text.indexOf('ped')), undefined);
  const call = analysis.nativeCallAt(text.length);
  assert.equal(call?.name, 'SET_ENTITY_HEALTH');
  assert.equal(call?.argument, 1);
  assert.equal(reference().native('SetEntityHealth')?.name, 'SET_ENTITY_HEALTH');
  assert.equal(reference().native(reference().native('SET_ENTITY_HEALTH')!.hash.toLowerCase())?.name, 'SET_ENTITY_HEALTH');
});
