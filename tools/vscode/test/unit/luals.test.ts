// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// LuaLS itself on the shipped examples, with the library and plugin: run when LUALS points at a
// lua-language-server executable (it is not installed by npm).
import assert from 'node:assert/strict';
import { spawnSync } from 'child_process';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { test } from 'node:test';
import { buildLibrary } from '../../src/luals/env';
import { BUILTIN, RUNTIME_PATH, RUNTIME_VERSION, nonstandardSymbols } from '../../src/luals/settings';
import { EXAMPLES, EXT } from './helpers';

const exe = process.env.LUALS;

test('LuaLS finds no undefined globals in the examples, natives in in-game bodies included', { skip: !exe && 'set LUALS to a lua-language-server executable' }, () => {
  const work = fs.mkdtempSync(path.join(os.tmpdir(), 'romevi-luals-'));
  try {
    const lib = path.join(work, 'library');
    fs.mkdirSync(lib);
    const sources: Record<string, string> = {};
    for (const f of ['server.lua', 'ingame.lua', 'natives.lua']) sources[f] = fs.readFileSync(path.join(EXT, 'data', 'api', 'lua', f), 'utf8');
    for (const f of buildLibrary(sources, { nativeUrl: 'https://x/{name}' })) fs.writeFileSync(path.join(lib, f.name), f.text);
    const ws = path.join(work, 'ws');
    fs.cpSync(EXAMPLES, ws, { recursive: true });
    // And a probe: a native called directly in a server script is undefined there.
    fs.mkdirSync(path.join(ws, 'probe'));
    fs.writeFileSync(path.join(ws, 'probe', 'manifest.lua'), "scripts { 'probe.lua' }\n");
    fs.writeFileSync(path.join(ws, 'probe', 'probe.lua'), 'local x = PLAYER_PED_ID()\nprint(x)\n');
    // Pluto's statements and expressions: nothing LuaLS says about their syntax is shown.
    const pluto = path.join(ws, 'pluto-probe');
    fs.mkdirSync(pluto);
    fs.writeFileSync(path.join(pluto, 'manifest.pluto'), "scripts { 'statements.lua', 'expressions.lua' }\n");
    // LuaLS's own `--check` reads .lua files only; the plugin treats both names alike.
    fs.copyFileSync(path.join(EXT, 'test', 'fixtures', 'pluto', 'samples.pluto'), path.join(pluto, 'statements.lua'));
    fs.writeFileSync(path.join(pluto, 'expressions.lua'), 'local function f(a: ?number = 1): string return $"{a ?? 2} is {a != 3}" end\nlocal x = f(a = 2) ? 1 : 2 ** 3\nprint(x)\n');
    const config = path.join(work, 'luarc.json');
    fs.writeFileSync(config, JSON.stringify({
      'runtime.version': RUNTIME_VERSION,
      'runtime.path': RUNTIME_PATH,
      'runtime.nonstandardSymbol': nonstandardSymbols(undefined),
      'runtime.builtin': BUILTIN,
      'workspace.library': [lib],
      'runtime.plugin': path.join(EXT, 'luals', 'plugin.lua'),
      'diagnostics.disable': ['redundant-parameter', 'need-check-nil', 'unused-local'],
    }));
    const log = path.join(work, 'log');
    const run = spawnSync(exe!, [`--check=${ws}`, `--configpath=${config}`, `--logpath=${log}`, '--checklevel=Warning', '--check_format=json', `--check_out_path=${path.join(log, 'check.json')}`, '--trust_all_plugins'], { encoding: 'utf8', timeout: 300_000 });
    const out = run.stdout + run.stderr;
    const report = path.join(log, 'check.json');
    assert.ok(fs.existsSync(report), `LuaLS wrote no report:\n${out}`);
    const problems = JSON.parse(fs.readFileSync(report, 'utf8')) as Record<string, { code: string; message: string }[]>;
    const inProbe = (file: string) => /pluto-probe/.test(decodeURIComponent(file));
    const codes = Object.entries(problems).filter(([file]) => inProbe(file)).flatMap(([file, list]) => list.map((p) => `${path.basename(file)}: ${p.code}: ${p.message}`));
    assert.deepEqual(codes.filter((c) => /: (miss|unexpect|unknown|err|exp-in-action|keyword|break-outside|unsupport|malformed)/.test(c)), [], out);
    const undefinedGlobals = Object.entries(problems).filter(([file]) => !inProbe(file)).flatMap(([file, list]) => list.filter((p) => p.code === 'undefined-global').map((p) => `${path.basename(file)}: ${p.message}`));
    assert.deepEqual(undefinedGlobals, ['probe.lua: Undefined global `PLAYER_PED_ID`.'], out);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
});
