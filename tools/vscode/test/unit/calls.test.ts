// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { LuaAnalysis, checkLua } from '../../src/lua/analysis';
import { argumentsAt, kindsOf } from '../../src/lua/calls';
import { tokenize } from '../../src/lua/tokens';
import { reference } from './helpers';

/** The checks' codes for `text`, each with the text it marks. */
function found(text: string): string[][] {
  return checkLua(new LuaAnalysis(text, 'server'), reference()).map((f) => [f.code, text.slice(f.start, f.end)]);
}

test('names the API does not have', () => {
  assert.deepEqual(found("Vehicle.Creat('x')"), [['unknown-member', 'Creat']]);
  assert.match(checkLua(new LuaAnalysis("Vehicle.Creat('x')", 'server'), reference())[0]!.message, /Vehicle\.Create/);
  // The script's own names, and what it adds itself.
  for (const own of ['local Vehicle = {} Vehicle.Creat()', 'Player.Greeting = 1', 'function Player.greet() end', 'x.Vehicle.Creat()', 'Garage.Open()']) {
    assert.deepEqual(found(own), [], own);
  }
});

test('calls on the wrong side', () => {
  assert.deepEqual(found('Server.Report({})'), [['wrong-side', 'Report']]);
  assert.deepEqual(found('InGameFunction(function() Timer.After(1, f) end)'), [['wrong-side', 'After']]);
  assert.deepEqual(found('Native.Ped.SET_PED_ARMOUR(1, 2)'), [['wrong-side', 'Native']]);
});

test('arguments the text shows to be wrong', () => {
  assert.deepEqual(found("Timer.After('soon', f)"), [['argument-kind', "'soon'"]]);
  assert.deepEqual(found('Player.Get(1, 2)'), [['too-many-arguments', '2']]);
  assert.deepEqual(found("Command.Register('x')"), [['missing-argument', 'Register']]);
});

test('arguments the text does not show are left alone', () => {
  for (const fine of ['Timer.After(later, f)', 'Timer.After(later())', 'Timer.After(...)', 'Timer.After(1 + 2, function(a, b) local x, y = 1, 2 end)', "Command.Register('x', |a, b| -> a)", "Player.Get(", 'Timer.After(-1, f)']) {
    assert.deepEqual(found(fine), [], fine);
  }
});

test('natives by domain, on both sides', () => {
  assert.deepEqual(found('player.Native.Entity.GET_ENTITY_HELTH(1)'), [['unknown-native', 'GET_ENTITY_HELTH']]);
  assert.deepEqual(found('player.Native.Await.Entity.GET_ENTITY_HEALTH(1)'), []);
  assert.deepEqual(found('InGameFunction(function() Native.Pedd.X() end)'), [['unknown-domain', 'Pedd']]);
});

test('arguments are cut at the call\'s own commas', () => {
  const count = (text: string) => argumentsAt(tokenize(text), 1)?.length;
  assert.deepEqual(['f()', 'f(a, {1, 2}, g(3, 4))', 'f(a,', 'f(function(a, b) return a, b end)'].map(count), [0, 3, undefined, 1]);
});

test('the kinds a type takes', () => {
  const kinds = (type: string) => [...(kindsOf(type, reference())?.kinds ?? ['any'])].sort();
  assert.deepEqual(kinds('string|integer'), ['number', 'string']);
  assert.deepEqual(kinds('integer?'), ['nil', 'number']);
  assert.deepEqual(kinds('Player|integer'), ['number']);
  assert.deepEqual(kinds('any'), ['any']);
  assert.deepEqual(kindsOf("'near'|'all'", reference())?.words, ['near', 'all']);
});
