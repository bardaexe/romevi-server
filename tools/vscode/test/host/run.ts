// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Runs the extension-host tests (suite.ts) in a downloaded VS Code, on a temporary server
// folder made of the shipped examples: `npm run test:host`.
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { runTests } from '@vscode/test-electron';

async function main(): Promise<void> {
  const ext = process.cwd();
  const repo = path.resolve(ext, '..', '..');
  const work = fs.mkdtempSync(path.join(os.tmpdir(), 'romevi-host-'));
  const server = path.join(work, 'server');
  fs.cpSync(path.join(repo, 'examples', 'resources'), path.join(server, 'resources'), { recursive: true });
  fs.writeFileSync(path.join(server, 'server.cfg'), 'sv_hostname "Test"\nsv_maxclients 3000\nensure [examples]\nensure nope\n');
  fs.writeFileSync(path.join(server, 'extra.cfg'), 'set population_crowd 3\n');
  fs.mkdirSync(path.join(server, 'resources', 'broken'));
  fs.writeFileSync(path.join(server, 'resources', 'broken', 'manifest.lua'), "scripts { 'missing.lua' }\nclient_script 'c.lua'\n");
  fs.mkdirSync(path.join(server, 'resources', 'pluto-demo'));
  fs.writeFileSync(path.join(server, 'resources', 'pluto-demo', 'manifest.pluto'), "scripts { 'server.pluto' }\n");
  fs.writeFileSync(path.join(server, 'resources', 'pluto-demo', 'server.pluto'), 'class Point\nend\nlocal p = = new Point()\n');
  // The Lua setup is not offered in the test: it would wait for an answer.
  fs.mkdirSync(path.join(server, '.vscode'));
  fs.writeFileSync(path.join(server, '.vscode', 'settings.json'), JSON.stringify({ 'romevi.lua.setup': 'never' }));
  try {
    await runTests({
      extensionDevelopmentPath: ext,
      extensionTestsPath: path.join(ext, 'out', 'test', 'host', 'suite.js'),
      launchArgs: [server, '--disable-extensions', `--user-data-dir=${path.join(work, 'user')}`],
      extensionTestsEnv: { ROMEVI_TEST_SERVER: server },
    });
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
