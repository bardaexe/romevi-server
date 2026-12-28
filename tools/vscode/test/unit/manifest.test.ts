// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { listFolder, manifestOf, resourceFolderOf } from '../../src/folders';
import { checkManifest } from '../../src/manifest/check';
import { manifestLists, scriptKind } from '../../src/manifest/parse';
import { scaffold } from '../../src/scaffold';
import { covered, exampleResources, manifestPath, reference, tempTree } from './helpers';

const check = (text: string, files?: string[]) => checkManifest(text, reference(), files ? { files } : undefined);
const messages = (text: string, files?: string[]) => check(text, files).map((finding) => finding.message);
const list = (n: number, name: (i: number) => string) => Array.from({ length: n }, (_, i) => `"${name(i)}"`).join(', ');

test('the shipped examples have no problems', () => {
  const resources = exampleResources();
  assert.ok(resources.length >= 5);
  for (const dir of resources) {
    const findings = checkManifest(fs.readFileSync(manifestPath(dir), 'utf8'), reference(), listFolder(dir));
    assert.deepEqual(findings, [], `${path.basename(dir)}: ${findings.map((f) => f.message).join('; ')}`);
  }
});

test("the reference's own example of every key has no problem", () => {
  for (const key of reference().api.manifest) assert.deepEqual(messages(key.example!), [], key.name);
});

test('a manifest gives its scripts and its mode', () => {
  const lists = manifestLists('compatible_mode = true\nscripts = [\n  "a.lua", # "no.lua"\n  \'b.lua\',\n]\n[permissions]\nscripts = "x"');
  assert.deepEqual(lists, { scripts: ['a.lua', 'b.lua'], compatibleMode: true });
  assert.equal(scriptKind(lists, 'b.lua', false), 'server');
  assert.equal(scriptKind(lists, 'A.lua', true), 'server');
  assert.equal(scriptKind(lists, 'other.lua', false), 'other');
  assert.deepEqual(manifestLists('compatible_mode = false'), { scripts: [], compatibleMode: false });
});

test('an unknown key has a near key suggested, and one that is no more what to write', () => {
  const text = 'scirpts = ["a.lua"]\nscript = "a.lua"';
  const findings = check(text);
  assert.deepEqual(findings.map((f) => f.message), [
    "unknown key 'scirpts' (did you mean 'scripts'?)",
    "unknown key 'script' (did you mean 'scripts'?)",
  ]);
  assert.equal(covered(text, findings[0]!), 'scirpts');
  assert.deepEqual(messages('server_scripts = ["a.lua"]\nshared_script = "b.lua"\nclient_script = "c.lua"'), [
    "'server_scripts' is now 'scripts'",
    "'shared_script' is gone: list those scripts first in 'scripts'",
    "'client_script' is gone: a resource's scripts run on the server, and what runs in players' games is an in-game function",
  ]);
  // Nothing to add: the schema marks it.
  assert.deepEqual(messages('fx_version = "cerulean"'), []);
});

test("a manifest's key below a table's line is told to go above it", () => {
  assert.match(messages('[permissions]\nemail = "x"\nscripts = ["a.lua"]')[0]!, /not of \[permissions\]: write it above/);
  assert.match(messages('[[data_files]]\nfile = "a.zmt"\nas = "x"\nmaps = []')[0]!, /not of \[\[data_files\]\]/);
});

test('files listed that do not exist are errors; another case is a warning', () => {
  const text = 'scripts = ["server.lua", "missing.lua", "Shared.lua"]';
  const findings = check(text, ['server.lua', 'shared.lua']);
  assert.equal(findings.length, 2);
  assert.equal(covered(text, findings[0]!), '"missing.lua"');
  assert.match(findings[0]!.message, /names missing.lua, which does not exist/);
  assert.equal(findings[0]!.severity, 'error');
  assert.match(findings[1]!.message, /but the file is shared.lua/);
  assert.equal(findings[1]!.severity, 'warning');
  assert.match(messages('[[data_files]]\nfile = "data/a.zmt"\nas = "x"', [])[0]!, /^`data_files` names data\/a.zmt/);
});

test('ui_sites: https host names only, no addresses or local names', () => {
  assert.deepEqual(messages('ui_sites = ["https://cdn.jsdelivr.net", "https://*.example.com", "https://a.example.com:8443"]'), []);
  const bad = messages('ui_sites = ["http://cdn.example.com", "https://10.0.0.1", "https://printer.local", "https://cdn.example.com/path", "https://localhost"]');
  assert.deepEqual(bad.map((message) => message.replace(/^in `ui_sites`, `[^`]*` /, '')), [
    'is not https://<host>: a page reaches sites over https only',
    'is an address in digits: name the site instead',
    'is a name of this machine or its network, which pages cannot reach',
    'has more than a host: write the site alone, without a path',
    'is not a host name on the web (like https://cdn.example.com)',
  ]);
});

test('pages, over the game or in the world, are files that exist', () => {
  const files = ['ui/sign.html', 'ui/sign.css'];
  assert.deepEqual(messages('dui_pages = ["ui/sign.html"]\nfiles = ["ui/*"]', files), []);
  assert.deepEqual(messages('ui_page = "ui/sign.html"', files), []);
  assert.match(messages('dui_pages = ["ui/gone.html"]', files)[0]!, /does not exist in the resource's folder/);
  assert.match(messages('ui_page = "ui/gone.html"', files)[0]!, /does not exist in the resource's folder/);
  assert.match(messages('dui_pages = ["https://example.com/sign.html"]', files)[0]!, /cannot be drawn into the world/);
  assert.match(messages('ui_page = "https://example.com"')[0]!, /a page on the web cannot be a resource's page/);
  assert.match(messages('dui_pages = ["ui/../sign.html"]', files)[0]!, /in `dui_pages`/);
});

test('patterns in files need a page and must match', () => {
  const files = ['ui/index.html', 'ui/app.js', 'ui/img/a.png'];
  assert.deepEqual(messages('ui_page = "ui/index.html"\nfiles = ["ui/**/*"]', files), []);
  assert.match(messages('ui_page = "ui/index.html"\nfiles = ["ui/*.css"]', files)[0]!, /matches no file of the resource/);
  assert.match(messages('files = ["ui/*.js"]', files)[0]!, /uses wildcards/);
});

test('gfx_movies are .gfx and .swf files that exist', () => {
  assert.deepEqual(messages('gfx_movies = ["hud/speed.gfx", "hud/old.swf"]', ['hud/speed.gfx', 'hud/old.swf']), []);
  assert.match(messages('gfx_movies = ["hud/speed.png"]')[0]!, /^in `gfx_movies`, `hud\/speed.png` is not a movie/);
  assert.match(messages('gfx_movies = ["hud/speed.gfx"]', [])[0]!, /^`gfx_movies` names hud\/speed.gfx, which does not exist/);
});

test("a page's own files do not count toward the 63 scripts and data files", () => {
  assert.deepEqual(messages(`ui_page = "ui/index.html"\nfiles = [${list(80, (i) => `ui/a${i}.png`)}]`), []);
  assert.match(messages(`files = [${list(80, (i) => `a${i}.json`)}]`)[0]!, /at most 63/);
});

test('paths and names follow the server rules', () => {
  for (const [text, says] of [
    ['scripts = ["@other/x.lua"]', /names another resource's file/],
    ['scripts = ["../x.lua"]', /uses `.` or `..`/],
    ['scripts = ["x.js"]', /is not a .lua, .json, .txt or .png file/],
    ['dependencies = ["Base"]', /has capital letters/],
    ['needs_mods = ["Benches"]', /has capital letters/],
    ['maps = ["maps/a.json"]', /is not a .lua file/],
    ['ui_page = "a.html"\nfiles = ["manifest.toml"]', /`files` lists manifest.toml/],
  ] as const) {
    assert.match(messages(text)[0]!, says);
  }
  for (const key of ['scripts', 'maps', 'files']) {
    assert.match(messages(`${key} = ["maps/a.pluto"]`)[0]!, /`maps\/a.pluto` ends in .pluto, which is not read: rename the file to `maps\/a.lua`/);
  }
  // The server takes a script listed in `files` too, and never sends it: no error.
  assert.deepEqual(check('scripts = ["a.lua"]\nfiles = ["a.lua"]', ['a.lua']).map((f) => f.severity), ['hint']);
});

test('a resource folder on disk is listed as the server lists it', () => {
  const root = tempTree({ 'manifest.toml': '', 'server.lua': '', 'ui/index.html': '', 'node_modules/x/y.js': '', '.git/HEAD': '' });
  try {
    assert.deepEqual(listFolder(root).files.sort(), ['manifest.toml', 'server.lua', 'ui/index.html']);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('a resource is a folder with a manifest.toml', () => {
  const root = tempTree({ 'one/manifest.toml': '', 'one/lib/a.lua': '', 'other/manifest.pluto': '' });
  try {
    assert.equal(manifestOf(path.join(root, 'one')), path.join(root, 'one', 'manifest.toml'));
    assert.equal(manifestOf(path.join(root, 'other')), undefined);
    assert.equal(resourceFolderOf(path.join(root, 'one', 'lib', 'a.lua')), path.join(root, 'one'));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('a new resource is manifest.toml and server.lua, and passes the checks', () => {
  for (const page of [false, true]) {
    const files = scaffold({ name: 'demo', page });
    assert.ok(files['manifest.toml'] && files['server.lua']);
    assert.deepEqual(messages(files['manifest.toml'], Object.keys(files)), []);
    assert.deepEqual(manifestLists(files['manifest.toml']).scripts, ['server.lua']);
  }
});
