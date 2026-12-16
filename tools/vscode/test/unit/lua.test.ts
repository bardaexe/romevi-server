// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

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
  const open = tokenize("Hash.Of('GET_");
  const last = open[open.length - 1]!;
  assert.equal(last.closed, false);
  assert.equal(tokenAt(open, text.length), undefined);
  assert.equal(tokenAt(open, last.end)?.value, 'GET_');
});

test('finds in-game function bodies and the call around a position', () => {
  const text = 'local F = InGameFunction(function(a, b)\n  if a then Thread.Wait(0) end\n  X(1)\nend)\nlocal y = 1';
  const tokens = tokenize(text);
  const [body] = inGameBodies(tokens, text.length);
  assert.ok(body);
  assert.equal(text.slice(body.start, body.end).trim(), 'if a then Thread.Wait(0) end\n  X(1)');
  const call = callAt(tokenize("Vehicle.Create('airbus', at, "), 29);
  assert.equal(call?.callee, 'Vehicle.Create');
  assert.equal(call?.argument, 2);
});

test('the shipped examples\' scripts have no problems', () => {
  for (const dir of exampleResources()) {
    const lists = manifestLists(parseManifest(fs.readFileSync(path.join(dir, 'manifest.lua'), 'utf8')));
    for (const script of lists.scripts) {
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
  assert.equal(analysis.sideAt(text.indexOf('Hud:RunForAll')), 'server');
});

test('bare natives, and server names in the game', () => {
  const text = [
    'local h = GET_ENTITY_HEALTH(ped)',
    'local F = InGameFunction(function()',
    "  Command.Run('x')",
    '  local p = PLAYER_PED_ID()',
    '  local q = Native.Player.PLAYER_PED_ID()',
    '  Server.Report({ p = q })',
    'end)',
  ].join('\n');
  const findings = checkLua(new LuaAnalysis(text, 'server'), reference());
  assert.deepEqual(findings.map((f) => [f.code, covered(text, f)]), [
    ['bare-native', 'GET_ENTITY_HEALTH'],
    ['server-global-in-game', 'Command'],
    ['bare-native', 'PLAYER_PED_ID'],
  ]);
  assert.match(findings[0]!.message, /player\.Native\.Entity\.GET_ENTITY_HEALTH/);
  assert.match(findings[2]!.message, /Native\.Player\.PLAYER_PED_ID/);
});

test('natives by name, alias or hash', () => {
  assert.equal(reference().native(reference().native('SET_ENTITY_HEALTH')!.hash.toLowerCase())?.name, 'SET_ENTITY_HEALTH');
});
