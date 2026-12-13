import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { listFolder } from '../../src/folders';
import { checkManifest } from '../../src/manifest/check';
import { manifestLists, parseManifest, scriptKind } from '../../src/manifest/parse';
import { covered, exampleResources, reference, tempTree } from './helpers';

function check(text: string, files?: string[]) {
  return checkManifest(parseManifest(text), reference(), files ? { files } : undefined);
}

test('the shipped examples have no problems', () => {
  const resources = exampleResources();
  assert.ok(resources.length >= 5);
  for (const dir of resources) {
    const text = fs.readFileSync(path.join(dir, 'manifest.lua'), 'utf8');
    const findings = checkManifest(parseManifest(text), reference(), listFolder(dir));
    assert.deepEqual(findings, [], `${path.basename(dir)}: ${findings.map((f) => f.message).join('; ')}`);
  }
});

test('parses calls, lists, chained calls and parentheses', () => {
  const text = [
    "fx_version 'cerulean'",
    "server_scripts { 'a.lua', \"b.lua\", -- a comment",
    "}",
    "client_script('c.lua')",
    "data_file 'DLC_ITYP_REQUEST' 'stream/x.ytyp'",
    "ui_page [[ui/index.html]]",
  ].join('\n');
  const parsed = parseManifest(text);
  assert.deepEqual(parsed.calls.map((c) => c.key), ['fx_version', 'server_scripts', 'client_script', 'data_file', 'ui_page']);
  const lists = manifestLists(parsed);
  assert.deepEqual(lists.server_scripts, ['a.lua', 'b.lua']);
  assert.deepEqual(lists.client_scripts, ['c.lua']);
  assert.equal(lists.ui_page, 'ui/index.html');
  assert.equal(parsed.calls[3]!.values.length, 2);
  assert.equal(scriptKind(lists, 'c.lua', false), 'legacy');
  assert.equal(scriptKind(lists, 'A.lua', true), 'server');
  assert.equal(scriptKind(lists, 'other.lua', false), 'other');
});

test('an unknown key is a warning, with a near key suggested', () => {
  const text = "server_scirpt 'server.lua'\nfoo 'x'";
  const findings = check(text);
  assert.equal(findings.length, 2);
  assert.match(findings[0]!.message, /unknown key `server_scirpt` \(did you mean `server_script`\?\); ignored/);
  assert.equal(covered(text, findings[0]!), 'server_scirpt');
  assert.match(findings[1]!.message, /^unknown key `foo`; ignored$/);
  assert.equal(findings[0]!.severity, 'warning');
});

test('a FiveM key ignored with a note says why; a quiet one says nothing', () => {
  const findings = check("fx_version 'cerulean'\nexports { 'x' }\nloadscreen 'index.html'");
  assert.equal(findings.length, 2);
  assert.match(findings[0]!.message, /`exports` is ignored: exports are registered from scripts with `exports\('name', function\)`/);
  assert.match(findings[1]!.message, /`loadscreen` is ignored: ROME VI has no loading-screen pages/);
});

test('files listed that do not exist are errors; another case is a warning', () => {
  const text = "server_scripts { 'server.lua', 'missing.lua', 'Shared.lua' }";
  const findings = check(text, ['server.lua', 'shared.lua']);
  assert.equal(findings.length, 2);
  assert.equal(covered(text, findings[0]!), "'missing.lua'");
  assert.match(findings[0]!.message, /names missing.lua, which does not exist/);
  assert.equal(findings[0]!.severity, 'error');
  assert.match(findings[1]!.message, /but the file is shared.lua/);
  assert.equal(findings[1]!.severity, 'warning');
});

test('client_scripts without legacy_client_scripts is refused; with it, it is not', () => {
  const without = check("server_script 'server.lua'\nclient_script 'client.lua'", ['server.lua', 'client.lua']);
  assert.equal(without.length, 1);
  assert.match(without[0]!.message, /add `legacy_client_scripts 'yes'`/);
  assert.equal(without[0]!.severity, 'error');
  assert.deepEqual(check("legacy_client_scripts 'yes'\nclient_script 'client.lua'", ['client.lua']), []);
  assert.match(check("legacy_client_scripts 'maybe'")[0]!.message, /takes 'yes' or 'no'/);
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

test('page files: patterns need a page and must match; the page must exist', () => {
  const files = ['ui/index.html', 'ui/app.js', 'ui/img/a.png'];
  assert.deepEqual(check("ui_page 'ui/index.html'\nfiles { 'ui/**/*' }", files), []);
  assert.match(check("ui_page 'ui/index.html'\nfiles { 'ui/*.css' }", files)[0]!.message, /matches no file of the resource/);
  assert.match(check("files { 'ui/*.js' }", files)[0]!.message, /uses wildcards/);
  assert.match(check("ui_page 'ui/missing.html'", files)[0]!.message, /does not exist in the resource's folder/);
  assert.match(check("ui_page 'https://example.com'")[0]!.message, /a page on the web cannot be a resource's page/);
});

test('paths and names follow the server rules', () => {
  assert.match(check("server_script '@other/x.lua'")[0]!.message, /names another resource's file/);
  assert.match(check("server_script '../x.lua'")[0]!.message, /uses `.` or `..`/);
  assert.match(check("server_script 'x.js'")[0]!.message, /is not a .lua, .json or .txt file/);
  assert.match(check("dependency 'Base'")[0]!.message, /has capital letters/);
  assert.equal(check("dependency '/server:5848'")[0]!.severity, 'information');
  assert.match(check("server_script 'manifest.lua'")[0]!.message, /lists manifest.lua/);
  assert.match(check("server_script 'a.lua'\nshared_script 'a.lua'", ['a.lua'])[0]!.message, /is a server script and also listed/);
});

test('a resource folder on disk is listed as the server lists it', () => {
  const root = tempTree({ 'manifest.lua': '', 'server.lua': '', 'ui/index.html': '', 'node_modules/x/y.js': '', '.git/HEAD': '' });
  try {
    assert.deepEqual(listFolder(root).files.sort(), ['manifest.lua', 'server.lua', 'ui/index.html']);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});
