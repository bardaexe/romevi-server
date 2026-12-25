// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { BOTH_MANIFESTS, listFolder, manifestOf, resourceFolderOf } from '../../src/folders';
import { checkManifest } from '../../src/manifest/check';
import { manifestLists, parseManifest, scriptKind } from '../../src/manifest/parse';
import { scaffold } from '../../src/scaffold';
import { covered, exampleResources, manifestPath, reference, tempTree } from './helpers';

function check(text: string, files?: string[]) {
  return checkManifest(parseManifest(text), reference(), files ? { files } : undefined);
}

test('the shipped examples have no problems', () => {
  const resources = exampleResources();
  assert.ok(resources.length >= 5);
  for (const dir of resources) {
    const text = fs.readFileSync(manifestPath(dir), 'utf8');
    const findings = checkManifest(parseManifest(text), reference(), listFolder(dir));
    assert.deepEqual(findings, [], `${path.basename(dir)}: ${findings.map((f) => f.message).join('; ')}`);
  }
});

test('parses calls, lists, chained calls and parentheses', () => {
  const text = [
    "description 'x'",
    "scripts { 'a.lua', \"b.lua\", -- a comment",
    "}",
    "script('c.lua')",
    "data_file 'DLC_ITYP_REQUEST' 'stream/x.ytyp'",
    "ui_page [[ui/index.html]]",
  ].join('\n');
  const parsed = parseManifest(text);
  assert.deepEqual(parsed.calls.map((c) => c.key), ['description', 'scripts', 'script', 'data_file', 'ui_page']);
  const lists = manifestLists(parsed);
  assert.deepEqual(lists.scripts, ['a.lua', 'b.lua', 'c.lua']);
  assert.equal(lists.ui_page, 'ui/index.html');
  assert.equal(parsed.calls[3]!.values.length, 2);
  assert.equal(scriptKind(lists, 'c.lua', false), 'server');
  assert.equal(scriptKind(lists, 'A.lua', true), 'server');
  assert.equal(scriptKind(lists, 'other.lua', false), 'other');
});

test('an unknown key is an error, with a near key suggested', () => {
  const text = "scirpts { 'server.lua' }\nfoo 'x'";
  const findings = check(text);
  assert.equal(findings.length, 2);
  assert.equal(findings[0]!.message, "unknown key 'scirpts' (did you mean 'scripts'?)");
  assert.equal(covered(text, findings[0]!), 'scirpts');
  assert.equal(findings[1]!.message, "unknown key 'foo'");
  assert.equal(findings[0]!.severity, 'error');
});

test('keys that are no more say what to write instead', () => {
  const findings = check("server_scripts { 'a.lua' }\nshared_script 'b.lua'\nclient_script 'c.lua'\nlegacy_client_scripts 'yes'\nfx_version 'cerulean'");
  assert.deepEqual(findings.map((f) => f.message), [
    "'server_scripts' is now 'scripts'",
    "'shared_script' is gone: list those scripts first in 'scripts'",
    "'client_script' is gone: a resource's scripts run on the server, and what runs in players' games is an in-game function",
    "'legacy_client_scripts' is gone: a resource's scripts run on the server, and what runs in players' games is an in-game function",
    "unknown key 'fx_version'",
  ]);
});

test('description, author and version take one quoted text', () => {
  assert.deepEqual(check("description 'a'\nauthor 'b'\nversion '1.0'"), []);
  assert.match(check('version(2)')[0]!.message, /takes one quoted text, not a number/);
  assert.match(check("author { 'a', 'b' }")[0]!.message, /takes one quoted text, not a table/);
});

test('files listed that do not exist are errors; another case is a warning', () => {
  const text = "scripts { 'server.lua', 'missing.lua', 'Shared.lua' }";
  const findings = check(text, ['server.lua', 'shared.lua']);
  assert.equal(findings.length, 2);
  assert.equal(covered(text, findings[0]!), "'missing.lua'");
  assert.match(findings[0]!.message, /names missing.lua, which does not exist/);
  assert.equal(findings[0]!.severity, 'error');
  assert.match(findings[1]!.message, /but the file is shared.lua/);
  assert.equal(findings[1]!.severity, 'warning');
});

test('ui_sites: https host names only, no addresses or local names, at most 32', () => {
  const page = "ui_page 'ui/index.html'\n";
  const files = ['ui/index.html'];
  assert.deepEqual(check(page + "ui_sites { 'https://cdn.jsdelivr.net', 'https://*.example.com', 'https://a.example.com:8443' }", files), []);
  const bad = check(page + "ui_sites { 'http://cdn.example.com', 'https://10.0.0.1', 'https://printer.local', 'https://cdn.example.com/path', 'https://localhost' }", files);
  assert.deepEqual(bad.map((f) => f.message.replace(/^in `ui_sites`, `[^`]*` /, '')), [
    'is not https://<host>: a page reaches sites over https only',
    'is an address in digits: name the site instead',
    'is a name of this machine or its network, which pages cannot reach',
    'has more than a host: write the site alone, without a path',
    'is not a host name on the web (like https://cdn.example.com)',
  ]);
  const many = Array.from({ length: 33 }, (_, i) => `'https://s${i}.example.com'`).join(', ');
  const tooMany = check(page + `ui_sites { ${many} }`, files);
  assert.equal(tooMany.length, 1);
  assert.match(tooMany[0]!.message, /at most 32 sites/);
  assert.match(check("ui_sites { 'https://cdn.example.com' }")[0]!.message, /does nothing without `ui_page`/);
});

test('pages drawn into the world take page files as `ui_page` does, and must exist', () => {
  const files = ['ui/sign.html', 'ui/sign.css'];
  assert.deepEqual(check("dui_page 'ui/sign.html'\nfiles { 'ui/sign.html', 'ui/sign.css' }", files), []);
  assert.deepEqual(check("dui_pages { 'ui/sign.html' }\nfiles { 'ui/*' }\nui_site 'https://cdn.example.com'", files), []);
  assert.match(check("dui_page 'ui/gone.html'", files)[0]!.message, /does not exist in the resource's folder/);
  assert.match(check("dui_page 'https://example.com/sign.html'", files)[0]!.message, /cannot be drawn into the world/);
  assert.match(check("dui_pages { 'ui/../sign.html' }", files)[0]!.message, /in `dui_pages`/);
});

test('page files: patterns need a page and must match; the page must exist', () => {
  const files = ['ui/index.html', 'ui/app.js', 'ui/img/a.png'];
  assert.deepEqual(check("ui_page 'ui/index.html'\nfiles { 'ui/**/*' }", files), []);
  assert.match(check("ui_page 'ui/index.html'\nfiles { 'ui/*.css' }", files)[0]!.message, /matches no file of the resource/);
  assert.match(check("files { 'ui/*.js' }", files)[0]!.message, /uses wildcards/);
  assert.match(check("ui_page 'ui/missing.html'", files)[0]!.message, /does not exist in the resource's folder/);
  assert.deepEqual(check("dui_pages { 'ui/index.html' }\nfiles { 'ui/*.js' }", files), []);
  assert.match(check("ui_page 'https://example.com'")[0]!.message, /a page on the web cannot be a resource's page/);
});

test('gfx_movies: .gfx and .swf files that exist, at most 8', () => {
  assert.deepEqual(check("gfx_movies { 'hud/speed.gfx', 'hud/old.swf' }", ['hud/speed.gfx', 'hud/old.swf']), []);
  assert.match(check("gfx_movie 'hud/speed.png'")[0]!.message, /^in `gfx_movie`, `hud\/speed.png` is not a movie: its name ends in .gfx or .swf/);
  assert.match(check("gfx_movie 'hud/speed.gfx'", [])[0]!.message, /^`gfx_movies` names hud\/speed.gfx, which does not exist/);
  const many = Array.from({ length: 9 }, (_, i) => `'m${i}.gfx'`).join(', ');
  assert.deepEqual(check(`gfx_movies { ${many} }`).map((f) => f.message), ['a resource lists at most 8 game movies']);
});

test("a page's own files do not count toward the 63 scripts and data files", () => {
  const list = (n: number, name: (i: number) => string) => Array.from({ length: n }, (_, i) => `'${name(i)}'`).join(', ');
  assert.deepEqual(check(`ui_page 'ui/index.html'\nfiles { ${list(40, (i) => `ui/a${i}.png`)} }\nfiles { ${list(40, (i) => `ui/b${i}.png`)} }`), []);
  assert.match(check(`files { ${list(40, (i) => `a${i}.json`)} }\nfiles { ${list(40, (i) => `b${i}.json`)} }`)[0]!.message, /at most 63/);
});

test("the reference's own example of every key has no problem", () => {
  for (const key of reference().api.manifest) {
    // `files` and `ui_sites` may be a page's: each example is tried beside one.
    const page = key.name === 'ui_page' ? '' : "\nui_page 'ui/index.html'";
    assert.deepEqual(check(`${key.example}${page}`), [], key.name);
  }
});

test('paths and names follow the server rules', () => {
  assert.match(check("script '@other/x.lua'")[0]!.message, /names another resource's file/);
  assert.match(check("script '../x.lua'")[0]!.message, /uses `.` or `..`/);
  assert.match(check("script 'x.js'")[0]!.message, /is not a .pluto, .lua, .json, .txt or .png file/);
  assert.match(check("dependency 'Base'")[0]!.message, /has capital letters/);
  assert.match(check("script 'manifest.lua'")[0]!.message, /lists manifest.lua/);
  // The server takes a script listed in `files` too, and never sends it: no error.
  assert.deepEqual(check("script 'a.lua'\nfile 'a.lua'", ['a.lua']).map((f) => f.severity), ['hint']);
});

test('a resource folder on disk is listed as the server lists it', () => {
  const root = tempTree({ 'manifest.lua': '', 'server.lua': '', 'ui/index.html': '', 'node_modules/x/y.js': '', '.git/HEAD': '' });
  try {
    assert.deepEqual(listFolder(root).files.sort(), ['manifest.lua', 'server.lua', 'ui/index.html']);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('a manifest is manifest.pluto, else manifest.lua; both are found out', () => {
  const root = tempTree({ 'new/manifest.pluto': '', 'old/manifest.lua': '', 'both/manifest.pluto': '', 'both/manifest.lua': '', 'none/x.lua': '', 'new/lib/a.pluto': '' });
  try {
    const at = (name: string) => manifestOf(path.join(root, name));
    assert.deepEqual(at('new'), { file: path.join(root, 'new', 'manifest.pluto'), both: false });
    assert.deepEqual(at('old'), { file: path.join(root, 'old', 'manifest.lua'), both: false });
    assert.deepEqual(at('both'), { file: path.join(root, 'both', 'manifest.pluto'), both: true });
    assert.equal(at('none'), undefined);
    assert.equal(resourceFolderOf(path.join(root, 'new', 'lib', 'a.pluto')), path.join(root, 'new'));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
  const findings = check("scripts { 'a.pluto' }", ['manifest.pluto', 'manifest.lua', 'a.pluto']);
  assert.deepEqual(findings.map((f) => f.message), [BOTH_MANIFESTS]);
  assert.match(check("script 'manifest.pluto'")[0]!.message, /lists manifest.pluto/);
});

test('x.pluto and x.lua in one list are refused; .pluto maps are fine', () => {
  const text = "scripts { 'lib/util.pluto', 'server.lua', 'lib/util.lua' }";
  const findings = check(text);
  assert.deepEqual(findings.map((f) => f.message), ["`scripts` lists both `lib/util.pluto` and `lib/util.lua`: `require('lib.util')` could mean either; remove one"]);
  assert.equal(covered(text, findings[0]!), "'lib/util.lua'");
  assert.match(check("maps { 'maps/a.lua', 'maps/a.pluto' }")[0]!.message, /^`maps` lists both `maps\/a.pluto` and `maps\/a.lua`/);
  assert.deepEqual(check("maps { 'maps/a.pluto' }", ['maps/a.pluto']), []);
  assert.match(check("maps { 'maps/a.json' }")[0]!.message, /is not a .pluto or .lua file/);
});

test("compatible_mode is 'on' or 'off', once", () => {
  assert.deepEqual(check("compatible_mode 'on'"), []);
  assert.deepEqual(check("compatible_mode 'off'"), []);
  assert.match(check("compatible_mode 'yes'")[0]!.message, /is 'on' or 'off', not 'yes'/);
  assert.match(check('compatible_mode(true)')[0]!.message, /is 'on' or 'off', not a boolean/);
  assert.match(check("compatible_mode 'on'\ncompatible_mode 'on'")[0]!.message, /set twice/);
  assert.match(check("compatible_mod 'on'")[0]!.message, /did you mean 'compatible_mode'/);
  assert.equal(manifestLists(parseManifest("compatible_mode 'on'")).compatibleMode, true);
  assert.equal(manifestLists(parseManifest("description 'x'")).compatibleMode, false);
});

test('a new resource is manifest.pluto and server.pluto, and passes the checks', () => {
  for (const page of [false, true]) {
    const files = scaffold({ name: 'demo', page });
    assert.ok(files['manifest.pluto'] && files['server.pluto']);
    assert.ok(!Object.keys(files).some((f) => f.endsWith('.lua')));
    assert.deepEqual(check(files['manifest.pluto'], Object.keys(files)), []);
  }
});
