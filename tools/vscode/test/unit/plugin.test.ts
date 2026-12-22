// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The LuaLS plugin's passes (luals/plugin.lua), run on Pluto: every rewrite's test line, and the
// environment of in-game functions.
import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import plutoTokens from '../../data/pluto-tokens.json';
import { EXT } from './helpers';
import { runPluto } from './plutoRun';

const plugin = fs.readFileSync(path.join(EXT, 'luals', 'plugin.lua'), 'utf8').replace(/\r\n/g, '\n');

/** Applies the diffs as LuaLS does, and fails on two that overlap. */
const APPLY = `
local function apply(text, compatible)
    local out, at = {}, 1
    for _, diff in ipairs(RomeviLower(text, compatible)) do
        if diff.start < at then error('overlapping diffs in: ' .. text) end
        out[#out + 1] = text:sub(at, diff.start - 1)
        out[#out + 1] = diff.text
        at = diff.finish + 1
    end
    out[#out + 1] = text:sub(at)
    return table.concat(out)
end
`;

/** The text LuaLS reads for `source`. */
function lowered(source: string, compatible = false): Promise<string> {
  return runPluto(`${plugin}\n${APPLY}\nreturn apply([==[\n${source}]==], ${compatible})`);
}

const withoutSuppression = (text: string) => text.replace(/^---@diagnostic disable: [^\n]*\n/, '');

test('every rewrite gives its test line', async () => {
  const report = await runPluto(`${plugin}\n${APPLY}
local wrong = {}
for _, row in ipairs(RomeviPlutoRewrites) do
    local got = apply(row.before, false):gsub('^%-%-%-@diagnostic disable: [^\\n]*\\n', '')
    if got ~= row.after then wrong[#wrong + 1] = row.name .. ':\\n  want ' .. row.after .. '\\n  got  ' .. got end
end
return #RomeviPlutoRewrites .. ' rows\\n' .. table.concat(wrong, '\\n')`);
  assert.match(report, /^\d\d rows\n$/);
});

test('the plugin has the operators and keywords of the token list', () => {
  const list = (name: string) => [...new RegExp(`local ${name} = \\{([^}]*)\\}`).exec(plugin)![1]!.matchAll(/'([^']+)'/g)].map((m) => m[1]!);
  const operators = list('OPERATORS');
  for (const operator of plutoTokens.operators) assert.ok(operators.includes(operator), operator);
  assert.deepEqual(list('PLUTO_KEYWORDS'), plutoTokens.keywords);
});

test('plain Lua is left as it is', async () => {
  const text = "local t = { a = 1, b = x }\nfor k, v in pairs(t) do print(k, v == 1 and 'a' or 'b') end\nobj:method(1 | 2, 3)\nlocal n\nobj:other()\nwhile a do break end\ncall(1, function()\n  local ok, why = f(2)\n  a, b = 1, 2\nend)";
  assert.equal(await lowered(text), text);
});

test('compatible mode: Pluto\'s words are names, their pluto_ forms are not', async () => {
  const text = 'local class = new(1)\nprint(class, switch, enum)';
  assert.equal(await lowered(text, true), text);
  assert.equal(withoutSuppression(await lowered('pluto_class A end', true)), 'A = {} do end');
});

test('only a file with Pluto\'s statements loses LuaLS\'s syntax errors', async () => {
  assert.match(await lowered('class A end'), /^---@diagnostic disable: .*unexpect-symbol/);
  assert.doesNotMatch(await lowered('local a = b ?? c'), /@diagnostic/);
});

test('in-game functions get the game\'s globals, lambdas too', async () => {
  assert.equal(await lowered('F = InGameFunction(function(a) print(a) end)'), 'F = InGameFunction(function(a) local _ENV = _INGAME; print(a) end)');
  assert.equal(await lowered('F = InGameFunction(|a| -> do print(a) end)'), 'F = InGameFunction(|a| -> do local _ENV = _INGAME; print(a) end)');
  assert.match(await lowered('F = InGameFunction(|a| -> g(a, 1))'), /^F = InGameFunction\(\|a\| ->\s+\(function\(\) local _ENV = _INGAME; return g\(a, 1\) end\)\(\)\)$/);
  assert.equal(await lowered("-- InGameFunction(function() end)\nx = 'InGameFunction(function() end)'"), "-- InGameFunction(function() end)\nx = 'InGameFunction(function() end)'");
});
