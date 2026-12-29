// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// RCON without a server: what is said, what proves it, and what a saved file restarts. The server's
// own tests (crates/romevi-server/src/rcon/tests.rs) sign in over the real port, and hold the same
// proofs against the same numbers.
import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import { Lines, SignInError, ServerResource, parseAddress, proofs, prove, proven, refusalText } from '../../src/rcon/protocol';
import { planFor, resourceToRestart } from '../../src/rcon/restart';
import { tempTree } from './helpers';

const filled = (byte: number) => Buffer.alloc(32, byte);
const hello = (over: object = {}) => ({ t: 'hello' as const, v: 1, salt: filled(1).toString('base64'), rounds: 600_000, nonce: filled(2).toString('base64'), ...over });

test('the proofs are the server\'s', () => {
  const { client, server } = proofs(filled(7), filled(1), filled(2), filled(3));
  assert.equal(client.toString('hex'), '65e441a5f750753890849ed95675321103f01a23a7fbb72e0a34d9f39a8d3b8a');
  assert.equal(server.toString('hex'), 'de603111450eee9b8fd7cf5ce55c22b9573bd40c8748aef766d720d73dbae7bc');
});

test('a sign-in proves the password and never says it', async () => {
  const password = 'seven lazy otters';
  const { login, owed } = await prove(hello(), password, filled(3), 'a test');
  assert.ok(!JSON.stringify(login).includes(password));
  assert.ok(proven(owed.toString('base64'), owed));
  // Another certificate, as of somebody between: another proof.
  const other = await prove(hello(), password, filled(4), 'a test');
  assert.ok(!proven(other.owed.toString('base64'), owed));
  for (const wrong of [undefined, '', 'AAAA', (login as { proof: string }).proof]) assert.ok(!proven(wrong, owed));
});

test('a server that asks for a cheap proof gets none', async () => {
  for (const over of [{ rounds: 1 }, { rounds: 1e12 }, { salt: '' }, { nonce: 'AAAA' }, { v: 2 }]) {
    await assert.rejects(prove(hello(over), 'seven lazy otters', filled(3), 'a test'), SignInError);
  }
});

test('lines are cut as they arrive', () => {
  const lines = new Lines();
  assert.deepEqual(lines.take(Buffer.from('{"t":"bus')), []);
  assert.deepEqual(lines.take(Buffer.from('y"}\n{"t":"log"}\n{')), [{ t: 'busy' }, { t: 'log' }]);
  assert.throws(() => lines.take(Buffer.from('no}\n')));
  assert.throws(() => new Lines().take(Buffer.from('[1]\n')));
});

test('addresses need a port', () => {
  assert.deepEqual(parseAddress('127.0.0.1:46061'), { host: '127.0.0.1', port: 46061 });
  assert.deepEqual(parseAddress('[::1]:5'), { host: '::1', port: 5 });
  for (const wrong of ['', 'localhost', 'a:0', 'a:70000', '::1:5', 'https://a:5', 'me@a:5']) assert.equal(parseAddress(wrong), undefined, wrong);
});

test('a refusal says what to do', () => {
  assert.match(refusalText({ t: 'refused', why: 'locked', retry: 61 }), /2 minutes/);
  assert.match(refusalText({ t: 'refused', why: 'locked', retry: 5 }), /1 minute\./);
});

test('a saved file restarts its own resource only', () => {
  const root = tempTree({
    'resources/[core]/hud/manifest.toml': '',
    'resources/[core]/hud/ui/index.html': '',
    'server.toml': '',
  });
  try {
    const at = (file: string) => resourceToRestart(path.join(root, file));
    assert.equal(at('resources/[core]/hud/ui/index.html'), 'hud');
    assert.equal(at('resources/[core]/hud/manifest.toml'), 'hud');
    for (const other of ['server.toml', 'resources/[core]/hud/README.md', 'resources/[core]/hud/.git/x.lua', 'resources/[core]/hud/node_modules/a/b.js']) {
      assert.equal(at(other), undefined, other);
    }
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('only what the server runs or failed to start is restarted', () => {
  const resource = (name: string, state: string): ServerResource => ({ name, state, category: null, why: null, script_time: null });
  const list = [resource('hud', 'running'), resource('shop', 'failed'), resource('old', 'stopped')];
  assert.deepEqual(planFor('hud', list), { restart: 'hud' });
  assert.deepEqual(planFor('shop', list), { restart: 'shop' });
  assert.ok('leave' in planFor('old', list));
  assert.ok('leave' in planFor('other', list));
});
