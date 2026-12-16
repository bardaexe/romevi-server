// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { checkCfg, settingChoices, settingRange } from '../../src/cfg/check';
import { parseCfg, wordAt } from '../../src/cfg/parse';
import { scanResources, serverFolderOf } from '../../src/folders';
import { EXAMPLES, REPO, covered, reference, tempTree } from './helpers';

const resources = scanResources(EXAMPLES);

function check(text: string, withResources = true) {
  return checkCfg(parseCfg(text), reference(), withResources ? { resources, exists: () => true } : {});
}

test('parses words, quotes, escapes and comments as the server does', () => {
  const [line] = parseCfg('set shop_name "Bob\\"s \\\\ shop" # a comment');
  assert.deepEqual(line!.words.map((w) => w.value), ['set', 'shop_name', 'Bob"s \\ shop']);
  assert.equal(line!.comment, 31);
  const [semi] = parseCfg('ensure a; ensure b');
  assert.equal(semi!.error?.message, 'use one directive per line');
  const [open] = parseCfg('sv_hostname "unfinished');
  assert.equal(open!.error?.message, 'unterminated quoted value');
  const [slash] = parseCfg('ensure chat // why');
  assert.deepEqual(slash!.words.map((w) => w.value), ['ensure', 'chat']);
  assert.equal(wordAt(line!, 5).index, 1);
});

test('the repository\'s example server.cfg and permissions.cfg have no problems', () => {
  for (const file of ['server.cfg.example', 'permissions.cfg.example']) {
    const findings = check(fs.readFileSync(path.join(REPO, file), 'utf8'), false);
    assert.deepEqual(findings, [], `${file}: ${findings.map((f) => f.message).join('; ')}`);
  }
});

// Lines the guides show that this checkout's server does not take yet (config.rs refuses
// them, and romevi-api.json has no such command): reported, not hidden.
const DOCUMENTED_NOT_IN_CODE = new Set<string>([]);

test('docs/site server.cfg examples have no unknown commands', () => {
  const site = path.join(REPO, 'docs', 'site');
  const blocks: string[] = [];
  const walk = (dir: string) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, e.name);
      if (e.isDirectory()) walk(full);
      else if (e.name.endsWith('.md')) for (const m of fs.readFileSync(full, 'utf8').matchAll(/```cfg\r?\n([\s\S]*?)```/g)) blocks.push(m[1]!);
    }
  };
  walk(site);
  assert.ok(blocks.length > 0);
  for (const block of blocks) {
    const findings = check(block, false).filter(
      (f) => (f.code === 'unknown-command' || f.code === 'syntax') && !DOCUMENTED_NOT_IN_CODE.has(block.slice(f.start, f.end)),
    );
    assert.deepEqual(findings.map((f) => f.message), [], block);
  }
});

test('unknown commands, console-only commands and ignored ones', () => {
  const text = 'sv_maxclient 32\nkick 1\nsets tags "rp"';
  const findings = check(text);
  assert.match(findings[0]!.message, /unsupported directive `sv_maxclient` \(did you mean `sv_maxclients`\?\)/);
  assert.equal(covered(text, findings[0]!), 'sv_maxclient');
  assert.match(findings[1]!.message, /`kick` is a console command, not a server.cfg line/);
  assert.equal(findings[2]!.severity, 'warning');
  assert.match(findings[2]!.message, /portal/);
});

test('values out of range, of the wrong kind, and arguments missing', () => {
  const text = [
    'sv_maxclients 200',
    'set population_crowd 2',
    'set hit_rewind_ms 1.5',
    'set telemetry maybe',
    'set voice_radius 500',
    'set verbosity loud',
    'add_ace group.admin command maybe',
    'endpoint_add_udp "localhost"',
    'set portal_url "https://example.com"',
    'set sv_tags "rp"',
    'exec',
    'set license_key "nope"',
    'add_blocked_name "two words"',
    'add_blocked_name abcdefghijklmnopqrstuvwxyz',
    'set master_directory maybe',
  ].join('\n');
  const findings = check(text);
  assert.deepEqual(findings.map((f) => f.message), [
    'sv_maxclients must be 2 to 128',
    'population_crowd must be 0 to 1.5',
    'hit_rewind_ms must be a whole number, 0 to 1000 milliseconds',
    'telemetry must be on or off',
    'voice_radius must be 1 to 100',
    'verbosity must be one of `error`, `warn`, `info`, `debug`, `trace`, not `loud`',
    '`add_ace` takes `allow` or `deny` as its decision, not `maybe`',
    'invalid endpoint address: `ip:port`, such as `0.0.0.0:46060`',
    'portal_url is no longer a server.cfg setting; see server.cfg.example',
    findings[9]!.message,
    '`exec` takes one argument: exec <file>',
    'license_key must be the key from the portal (romevi_sk_...)',
    'add_blocked_name takes one word, without spaces',
    'add_blocked_name takes one word of up to 20 characters',
    findings[14]!.message,
  ]);
  assert.equal(findings[9]!.code, 'ignored-setting');
  // The central host's settings left: whatever the value, a warning and nothing else.
  assert.equal(findings[14]!.code, 'ignored-setting');
  assert.equal(findings[14]!.severity, 'warning');
  // The old endpoint line still starts the server, with a word to rename it.
  const renamed = check('endpoint_add_tcp "0.0.0.0:46060"');
  assert.deepEqual(renamed.map((f) => [f.code, f.severity]), [['renamed-command', 'warning']]);
  assert.deepEqual(check('endpoint_add_udp "0.0.0.0:46060"'), []);
  assert.deepEqual(
    check('endpoint_add_udp "0.0.0.0:1"\nendpoint_add_udp "0.0.0.0:2"').map((f) => f.code),
    ['duplicate-endpoint'],
  );
  assert.deepEqual(check('sv_maxclients 32\nset population_crowd 0.5\nset telemetry off\nset voice_radius 30\nset verbosity debug\nset my_var "anything"\nadd_blocked_name admin'), []);
});

test('ensure and start: resources and [categories] from the resources folder', () => {
  const text = 'ensure hud-demo\nensure [examples]\nstart valet\nensure missing\nensure [nope]\nensure Bad_Name';
  const findings = check(text);
  assert.equal(findings.length, 3);
  assert.equal(covered(text, findings[0]!), 'missing');
  assert.equal(findings[0]!.code, 'unknown-resource');
  assert.equal(covered(text, findings[1]!), '[nope]');
  assert.match(findings[2]!.message, /capital letters/);
});

test('a server folder: resources found in [category] folders, duplicates reported', () => {
  const root = tempTree({
    'server.cfg': '',
    'resources/[core]/chat/manifest.lua': '',
    'resources/[core]/[nested]/map/manifest.lua': '',
    'resources/solo/manifest.lua': '',
    'resources/[extra]/solo/manifest.lua': '',
  });
  try {
    assert.equal(serverFolderOf(path.join(root, 'server.cfg')), root);
    const index = scanResources(path.join(root, 'resources'));
    assert.deepEqual([...index.categories].sort(), ['[core]', '[extra]', '[nested]']);
    const findings = checkCfg(parseCfg('ensure chat\nensure map\nensure [nested]\nensure solo'), reference(), { resources: index });
    assert.equal(findings.length, 1);
    assert.equal(findings[0]!.code, 'duplicate-resource');
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('setting ranges and choices come from the reference', () => {
  const ref = reference();
  assert.deepEqual(settingRange(ref.settings.get('voice_radius')!), { min: 1, max: 100, unit: null });
  assert.deepEqual(settingChoices(ref.settings.get('verbosity')!), ['error', 'warn', 'info', 'debug', 'trace']);
  assert.deepEqual(settingChoices(ref.settings.get('telemetry')!), ['on', 'off']);
});
