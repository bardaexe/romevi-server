// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { isServerToml, scanResources, serverFolderOf } from '../../src/folders';
import { checkLists } from '../../src/toml/check';
import { entryAt, inside, readKeys, scan } from '../../src/toml/scan';
import { EXT, EXAMPLES, REPO, covered, tempTree } from './helpers';

const values = (text: string, list: 'include' | 'start') => scan(text)[list]?.entries.map((entry) => entry.value);

test('finds the two lists wherever TOML lets them be', () => {
  const text = [
    '# include = ["no.toml"]',
    'include = ["permissions.toml", \'city.toml\'] # both kinds of quotes',
    '[server]',
    'name = "start = [\\"no\\"]"',
    'include = ["below.toml"]',
    '[resources]',
    'entity_limit = 5',
    'start = [',
    '  "base", # "no"',
    '  "[core]",',
    '  "b\\u0061d",',
    ']',
    '[money]',
    'start = ["no"]',
  ].join('\n');
  assert.deepEqual(values(text, 'include'), ['permissions.toml', 'city.toml']);
  assert.deepEqual(values(text, 'start'), ['base', '[core]', 'bad']);
  const base = scan(text).start!.entries[0]!;
  assert.equal(covered(text, base), '"base"');
  assert.deepEqual(values('resources.start = ["a"]', 'start'), ['a']);
  assert.deepEqual(values('["resources"]\r\n"start" = ["a"]', 'start'), ['a']);
});

test('reads what it can of a file with a mistake in it', () => {
  assert.deepEqual(values('[resources]\nstart = ["a", "b', 'start'), ['a', 'b']);
  assert.deepEqual(values('[resources\nnonsense here\nstart = ["a"]', 'start'), ['a']);
  assert.deepEqual(scan('= 5\n"""open'), { modFiles: [] });
});

test('an entry is found from inside its quotes', () => {
  const text = '[resources]\nstart = ["", "chat"]';
  const { start } = scan(text);
  assert.equal(entryAt(start, text.indexOf('""') + 1)?.value, '');
  assert.equal(entryAt(start, text.indexOf('chat') + 2)?.value, 'chat');
  assert.equal(entryAt(start, text.indexOf('""')), undefined);
});

test('every key is read with its table, its place and its value', () => {
  const text = 'mode = true # on\nlist = [{ file = "a" }, "b"]\n[t]\nname = "x"\n[[u]]\n"n" = 5';
  const keys = readKeys(text);
  assert.deepEqual(keys.map((key) => [key.table, covered(text, key), key.word]), [
    ['', 'mode', 'true'], ['', 'list', undefined], ['t', 'name', undefined], ['u', '"n"', '5'],
  ]);
  assert.deepEqual(keys[1]!.list!.entries.map((entry) => entry.value), ['b']);
  assert.equal(keys[2]!.text!.value, 'x');
});

test('a name is replaced between its quotes, closed or not', () => {
  for (const [text, name] of [['a = ["chat"]', 'chat'], ["a = ['ch", 'ch'], ['a = ["', '']]) {
    assert.equal(covered(text!, inside(text!, readKeys(text!)[0]!.list!.entries[0]!)), name);
  }
});

test('resources, categories and files that are not there are said', () => {
  const text = 'include = ["there.toml", "gone.toml", "secrets.toml", "old.cfg"]\n[resources]\nstart = ["[examples]", "hud-demo", "hud-dmo", "Bad", "[none]", "hud-demo"]';
  const resources = scanResources(EXAMPLES);
  const found = checkLists(scan(text), { resources, exists: (file) => file === 'there.toml' });
  assert.deepEqual(
    found.map((finding) => [covered(text, finding), finding.code]),
    [
      ['"gone.toml"', 'missing-file'],
      ['"secrets.toml"', 'include-secrets'],
      ['"old.cfg"', 'include-kind'],
      ['"hud-dmo"', 'unknown-resource'],
      ['"Bad"', 'name'],
      ['"[none]"', 'unknown-category'],
      ['"hud-demo"', 'listed-twice'],
    ],
  );
  assert.match(found[3]!.message, /did you mean `hud-demo`/);
  assert.deepEqual(checkLists(scan('[resources]\nstart = ["any"]'), {}), []);
});

test('a mod\'s own file that is not there is said', () => {
  const text = '[mod.signs]\npath = "signs.zip"\n[mod.hud]\npath = "there.zip"\n[other]\npath = "x"';
  const found = checkLists(scan(text), { exists: (file) => file === 'there.zip' });
  assert.deepEqual(found.map((finding) => [covered(text, finding), finding.code]), [['"signs.zip"', 'missing-file']]);
});

test('the starters have no problems', () => {
  for (const file of ['server.example.toml', 'permissions.example.toml', 'secrets.example.toml']) {
    const text = fs.readFileSync(path.join(REPO, file), 'utf8');
    assert.deepEqual(checkLists(scan(text), {}), [], file);
    assert.ok(isServerToml(path.join(REPO, 'nowhere', file), text), file);
  }
});

test('a server\'s files are told from other TOML', () => {
  const root = tempTree({
    'server/server.toml': '',
    'server/city.toml': '',
    'server/resources/chat/manifest.toml': '',
    'server/resources/chat/data.toml': '',
    'other/server.toml': '',
  });
  try {
    const file = (name: string) => path.join(root, name);
    assert.equal(serverFolderOf(file('server/city.toml')), path.join(root, 'server'));
    assert.ok(isServerToml(file('server/server.toml'), ''));
    assert.ok(isServerToml(file('server/city.toml'), ''));
    assert.ok(!isServerToml(file('server/resources/chat/data.toml'), ''), 'a resource\'s own file');
    assert.ok(!isServerToml(file('other/server.toml'), ''), 'another program\'s server.toml');
    assert.ok(!isServerToml(file('server/relay.toml'), ''));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('the schemas the extension names are those the starters name', () => {
  const contributed = JSON.parse(fs.readFileSync(path.join(EXT, 'package.json'), 'utf8')).contributes.tomlValidation as { url: string }[];
  for (const starter of ['server.example.toml', 'relay.example.toml', 'mods.example.toml']) {
    const [first] = fs.readFileSync(path.join(REPO, starter), 'utf8').split(/\r?\n/);
    const url = first!.replace('#:schema ', '');
    assert.ok(contributed.some((rule) => rule.url === url), url);
  }
  for (const name of ['server', 'relay', 'mods', 'manifest']) {
    const { $id } = JSON.parse(fs.readFileSync(path.join(EXT, 'data', 'api', `${name}.schema.json`), 'utf8'));
    assert.equal($id, `https://docs.romevi.net/schema/${name}.json`);
    assert.ok(contributed.some((rule) => rule.url === $id), $id);
  }
});
