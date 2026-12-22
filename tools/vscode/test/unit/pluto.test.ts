// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Pluto's own parser on scripts (src/pluto/), the tokenizer's Pluto forms, and LuaLS's settings.
import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import plutoTokens from '../../data/pluto-tokens.json';
import { LuaAnalysis } from '../../src/lua/analysis';
import { blockEnd, inGameBodies } from '../../src/lua/structure';
import { tokenize } from '../../src/lua/tokens';
import { nonstandardSymbols, runtimeVersion, settingEnum } from '../../src/luals/settings';
import { MAX_SCRIPT_BYTES, PlutoChecker, PlutoProblem, compileTimeCalls, isCheckedFile } from '../../src/pluto/check';
import { EXT, exampleResources, scriptPath, tempTree } from './helpers';

const WORKER = path.join(EXT, 'dist', 'pluto-worker.js');

/** Far beyond what a small script takes, so a busy machine never fails a test. */
const GENEROUS_LIMIT_MS = 60_000;

async function check(text: string, compatible = false): Promise<PlutoProblem[]> {
  const checker = new PlutoChecker(WORKER, GENEROUS_LIMIT_MS);
  try {
    const problems = await checker.check(text, { compatible });
    assert.ok(!problems.some((p) => p.code === 'not-checked'), 'the check was made');
    return problems;
  } finally {
    checker.dispose();
  }
}

const errors = (problems: PlutoProblem[]) => problems.filter((p) => p.severity === 'error');

test('a syntax error is on its line and column', async () => {
  const [problem, ...rest] = await check("print('é')\nlocal x = = 1\n");
  assert.deepEqual(rest, []);
  assert.deepEqual([problem!.severity, problem!.line, problem!.startColumn, problem!.endColumn], ['error', 1, 10, 11]);
  assert.match(problem!.message, /^unexpected symbol near '='/);
});

test('a keyword conflict depends on compatible mode', async () => {
  assert.equal(errors(await check('print(new(1))')).length, 1);
  assert.deepEqual(errors(await check('print(new(1))', true)), []);
  assert.deepEqual(errors(await check('class A end')), []);
  const [problem] = errors(await check('class A end', true));
  assert.equal(problem!.line, 0);
  // The text put before line 1 does not show in the columns.
  assert.ok(problem!.startColumn >= 0 && problem!.endColumn <= 'class A end'.length);
});

test('a manifest is read in compatible mode', async () => {
  const text = "description 'x'\nclass 'y'\nscripts { 'server.pluto' }\n";
  assert.deepEqual(errors(await check(text, true)), []);
});

test('Pluto\'s warnings are warnings, named', async () => {
  const problems = await check('local a = 1\nlocal a = 2\nreturn a\n');
  const shadow = problems.find((p) => p.code === 'var-shadow');
  assert.ok(shadow);
  assert.deepEqual([shadow.severity, shadow.line], ['warning', 1]);
  assert.match(shadow.message, /duplicate local declaration/);
  assert.doesNotMatch(shadow.message, /\[var-shadow\]/);
});

test('a call made while compiling is refused without compiling', async () => {
  const text = 'local x = $io.contents("server.cfg")\nlocal y = = 1';
  // The syntax error of line 2 is not reported: the text never reached the compiler.
  const problems = await check(text);
  assert.deepEqual(problems.map((p) => [p.code, p.line, p.startColumn]), [['compile-time-call', 0, 10]]);
  assert.equal(compileTimeCalls('$include "x.pluto"', { compatible: false }).length, 1);
  assert.deepEqual(compileTimeCalls('$define A = 1\n$if A == 1 then\n$end\nprint($"{io.x}", "$io.x()") -- $io.x()', { compatible: false }), []);
});

test('a script that takes too long is stopped, and the next one is checked', async () => {
  // A worker that never answers its first text.
  const root = tempTree({
    'worker.js': "const { parentPort } = require('worker_threads');\nparentPort.on('message', (m) => { if (m.text !== 'slow') parentPort.postMessage({ id: m.id, warnings: [] }); });\n",
  });
  const slow = new PlutoChecker(path.join(root, 'worker.js'), 1);
  const next = new PlutoChecker(path.join(root, 'worker.js'), GENEROUS_LIMIT_MS);
  try {
    assert.deepEqual((await slow.check('slow', { compatible: false }))?.map((p) => p.code), ['time-limit']);
    assert.deepEqual((await slow.check('slow', { compatible: false }))?.map((p) => p.code), ['time-limit']);
    assert.deepEqual(await next.check('fast', { compatible: false }), []);
  } finally {
    slow.dispose();
    next.dispose();
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('a large script is checked to its end, and so are those after it', async () => {
  const checker = new PlutoChecker(WORKER, GENEROUS_LIMIT_MS);
  const line = "print('größe')\n";
  // Beyond the WebAssembly stack (64 KiB), and close to the largest script a server takes.
  const sizes = [100 * 1024, 1024 * 1024, MAX_SCRIPT_BYTES - 1024];
  try {
    for (const size of sizes) {
      const lines = Math.floor(size / Buffer.byteLength(line));
      const text = line.repeat(lines);
      assert.deepEqual(errors(await checker.check(text, { compatible: false })), [], `${size} bytes`);
      const problems = errors(await checker.check(`${text}local x = = 1`, { compatible: false }));
      assert.deepEqual(problems.map((p) => [p.code, p.line, p.startColumn]), [['syntax', lines, 10]], `${size} bytes`);
    }
    assert.deepEqual(errors(await checker.check('local x = = 1', { compatible: false })).map((p) => p.line), [0]);
  } finally {
    checker.dispose();
  }
});

test('a check that fails is reported, and the next script gets a new worker', async () => {
  // Each worker fails for good after one bad text, as a broken compiler does.
  const root = tempTree({
    'worker.js': `const { parentPort } = require('worker_threads');
let broken = false;
parentPort.on('message', (m) => {
  if (m.text === 'exit') process.exit(3);
  if (m.text === 'throw') throw new Error('thrown');
  broken ||= m.text === 'fail';
  parentPort.postMessage({ id: m.id, warnings: [], failed: broken ? 'memory access out of bounds' : undefined });
});
`,
  });
  const checker = new PlutoChecker(path.join(root, 'worker.js'), GENEROUS_LIMIT_MS);
  try {
    for (const [text, why] of [['fail', /memory access out of bounds/], ['exit', /stopped with code 3/], ['throw', /thrown/]] as const) {
      const problems = await checker.check(text, { compatible: false });
      assert.deepEqual(problems.map((p) => [p.code, p.severity]), [['not-checked', 'warning']], text);
      assert.match(problems[0]!.message, why);
      assert.deepEqual(await checker.check('good', { compatible: false }), [], `after ${text}`);
    }
  } finally {
    checker.dispose();
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('which files are checked: a resource\'s scripts, and .pluto anywhere', async () => {
  assert.ok(isCheckedFile('a.pluto', false) && isCheckedFile('a.pluto', true) && isCheckedFile('a.lua', true));
  assert.ok(!isCheckedFile('a.lua', false) && !isCheckedFile('a.json', true));
  const checker = new PlutoChecker(WORKER, GENEROUS_LIMIT_MS);
  try {
    const [problem, ...rest] = await checker.check(' '.repeat(MAX_SCRIPT_BYTES + 1), { compatible: false });
    assert.deepEqual([problem!.code, problem!.message, rest], ['not-checked', 'Pluto could not check this file: it is larger than 4 MiB', []]);
  } finally {
    checker.dispose();
  }
});

test('the examples and our samples compile', async () => {
  for (const dir of exampleResources()) {
    const file = scriptPath(dir, 'server');
    if (fs.existsSync(file)) assert.deepEqual(errors(await check(fs.readFileSync(file, 'utf8'))), [], file);
  }
  const samples = path.join(EXT, 'test', 'fixtures', 'pluto', 'samples.pluto');
  assert.deepEqual(errors(await check(fs.readFileSync(samples, 'utf8'))), []);
});

test('the token list is as romevi-api writes it', () => {
  assert.deepEqual(Object.keys(plutoTokens), ['pluto', 'keywords', 'blockOpeners', 'operators']);
  assert.deepEqual(plutoTokens.operators.map((o) => o.length), plutoTokens.operators.map((o) => o.length).sort((a, b) => b - a));
});

test('the tokenizer reads Pluto\'s operators, numerals, names and strings', () => {
  const values = (text: string) => tokenize(text).map((t) => t.value);
  for (const operator of plutoTokens.operators) assert.deepEqual(values(`a ${operator} b`), ['a', operator, 'b']);
  assert.deepEqual(values('c ? .5 : a?.b'), ['c', '?', '.5', ':', 'a', '?', '.', 'b']);
  assert.deepEqual(values('1_000 0b10_1 0o17 0xFF 1..2'.replace('1..2', '1e-3')), ['1_000', '0b10_1', '0o17', '0xFF', '1e-3']);
  assert.deepEqual(values('größe = 1'), ['größe', '=', '1']);
  const [, , text, after] = tokenize('s = $"a {f("}", \'"\')} b" x');
  assert.equal(text!.value, '$"a {f("}", \'"\')} b"');
  assert.ok(text!.interpolated && text!.closed);
  assert.equal(after!.value, 'x');
  assert.equal(tokenize('class')[0]!.kind, 'keyword');
  assert.equal(tokenize('class', { compatible: true })[0]!.kind, 'name');
  assert.equal(tokenize('pluto_class', { compatible: true })[0]!.kind, 'keyword');
});

test('every block form ends where Pluto ends it', () => {
  const blocks = [
    'if a do b() end',
    'if a then b() elseif c do d() else e() end',
    'switch x do case 1: if y then z() end break default: w() end',
    'class A extends B.C function f() end static function g() end end',
    'class A begin x = 1 end',
    'enum E begin A, B end',
    'enum class E do A end',
    'local f = |a| -> a + 1',
    'local f = |a| -> do return a end',
    'while a do b() end for i = 1, 2 do c() end',
    'repeat a() until b',
    'export function f() end',
    't.end = 1 x = { class = 1, if = 2 } o:new(1)',
  ];
  for (const block of blocks) {
    const tokens = tokenize(`${block} end after`);
    assert.equal(blockEnd(tokens, 0), tokens.length - 2, block);
  }
  const compatible = tokenize('class = 1 switch(enum) pluto_switch x do case 1: a() end end after', { compatible: true });
  assert.equal(blockEnd(compatible, 0), compatible.length - 2);
});

test('lambdas are in-game functions too', () => {
  const body = (text: string) => inGameBodies(tokenize(text), text.length).map((b) => text.slice(b.start, b.end).trim());
  assert.deepEqual(body('F = InGameFunction(|a, b| -> g(a, { b }), 2)'), ['g(a, { b })']);
  assert.deepEqual(body('F = InGameFunction(|| -> do g() end)'), ['g()']);
  assert.deepEqual(body('F = InGameFunction(function(a) switch a do case 1: break end end)'), ['switch a do case 1: break end']);
  const text = 'class = 1 F = InGameFunction(function() class = 2 end) Command.X()';
  assert.equal(new LuaAnalysis(text, 'server', true).sideAt(text.indexOf('Command')), 'server');
});

test('LuaLS is told what it knows of Pluto', () => {
  const lua = { contributes: { configuration: [{ properties: {} }, { properties: {
    'Lua.runtime.version': { enum: ['Lua 5.4', 'Lua 5.5'] },
    'Lua.runtime.nonstandardSymbol': { items: { enum: ['//', '+=', '!=', '||', '~=', 'continue'] } },
  } }] } };
  assert.equal(runtimeVersion(settingEnum(lua, 'Lua.runtime.version')), 'Lua 5.5');
  assert.equal(runtimeVersion(['Lua 5.4']), 'Lua 5.4');
  assert.equal(runtimeVersion(undefined), 'Lua 5.4');
  assert.deepEqual(nonstandardSymbols(settingEnum(lua, 'Lua.runtime.nonstandardSymbol', true)), ['!=', 'continue', '+=']);
});
