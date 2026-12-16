// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// The extension's copy of docs/api must be the checkout's: `npm run sync` makes it.
import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { SCHEMA_VERSION } from '../../src/api';
import { EXT, REPO, reference } from './helpers';

function files(dir: string, base = dir): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const full = path.join(dir, e.name);
    return e.isDirectory() ? files(full, base) : [path.relative(base, full).replace(/\\/g, '/')];
  }).sort();
}

const read = (p: string) => fs.readFileSync(p, 'utf8').replace(/\r\n/g, '\n');

test('data/api is an up-to-date copy of docs/api (run `npm run sync` if not)', () => {
  const source = path.join(REPO, 'docs', 'api');
  const copy = path.join(EXT, 'data', 'api');
  assert.ok(fs.existsSync(copy), 'data/api is missing: run `npm run sync`');
  assert.deepEqual(files(copy), files(source), 'data/api has other files than docs/api: run `npm run sync`');
  for (const file of files(source)) {
    assert.ok(read(path.join(copy, file)) === read(path.join(source, file)), `data/api/${file} is stale: run \`npm run sync\``);
  }
});

test('the reference is of the schema the extension reads', () => {
  const ref = reference();
  assert.equal(ref.api.schema_version, SCHEMA_VERSION);
  assert.ok(ref.nativeList.length > 1000);
  assert.ok(ref.cfgCommands.has('ensure'));
  assert.ok(ref.manifestKeys.has('script'));
  assert.ok(!ref.manifestKeys.has('server_script'));
});

test('the server.cfg grammar knows every server.cfg command, and only those', () => {
  const grammar = fs.readFileSync(path.join(EXT, 'syntaxes', 'romevi-cfg.tmLanguage.json'), 'utf8');
  const words = new Set([...grammar.matchAll(/\\\\s\*\(([a-z_|]+)\)\\\\b/g)].flatMap((m) => m[1]!.split('|')));
  const cfg = [...reference().cfgCommands.keys()].sort();
  assert.deepEqual([...words].sort(), cfg, 'regenerate syntaxes/romevi-cfg.tmLanguage.json');
});
