// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Runs the extension-host tests (suite.ts) in a downloaded VS Code, on a temporary server
// folder made of the shipped examples: `npm run test:host`.
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { downloadAndUnzipVSCode, resolveCliArgsFromVSCodeExecutablePath, runTests } from '@vscode/test-electron';
import { spawnSync } from 'child_process';

async function main(): Promise<void> {
  const ext = process.cwd();
  const repo = path.resolve(ext, '..', '..');
  const work = fs.mkdtempSync(path.join(os.tmpdir(), 'romevi-host-'));
  const server = path.join(work, 'server');
  fs.cpSync(path.join(repo, 'examples', 'resources'), path.join(server, 'resources'), { recursive: true });
  fs.writeFileSync(
    path.join(server, 'server.toml'),
    'include = ["gone.toml"]\n\n[server]\nname = "Test"\n\n[resources]\nstart = ["[examples]", "nope"]\n',
  );
  fs.mkdirSync(path.join(server, 'resources', 'broken'));
  fs.writeFileSync(path.join(server, 'resources', 'broken', 'manifest.lua'), "scripts { 'missing.lua' }\nclient_script 'c.lua'\n");
  fs.mkdirSync(path.join(server, 'resources', 'pluto-demo'));
  fs.writeFileSync(path.join(server, 'resources', 'pluto-demo', 'manifest.pluto'), "scripts { 'server.pluto' }\n");
  fs.writeFileSync(path.join(server, 'resources', 'pluto-demo', 'server.pluto'), 'class Point\nend\nlocal p = = new Point()\n');
  // The Lua setup is not offered in the test: it would wait for an answer.
  fs.mkdirSync(path.join(server, '.vscode'));
  fs.writeFileSync(path.join(server, '.vscode', 'settings.json'), JSON.stringify({ 'romevi.lua.setup': 'never' }));
  const profile = [`--user-data-dir=${path.join(work, 'user')}`, `--extensions-dir=${path.join(work, 'extensions')}`];
  try {
    // The TOML extension this one builds on: without it, VS Code does not start this one.
    const { extensionDependencies } = JSON.parse(fs.readFileSync(path.join(ext, 'package.json'), 'utf8')) as { extensionDependencies: string[] };
    const vscodeExecutablePath = await downloadAndUnzipVSCode();
    const [cli] = resolveCliArgsFromVSCodeExecutablePath(vscodeExecutablePath);
    for (const id of extensionDependencies) {
      const { status } = spawnSync(`"${cli}"`, [...profile.map((option) => `"${option}"`), '--install-extension', id], { stdio: 'inherit', shell: true });
      if (status !== 0) throw new Error(`could not install ${id}`);
    }
    await runTests({
      vscodeExecutablePath,
      extensionDevelopmentPath: ext,
      extensionTestsPath: path.join(ext, 'out', 'test', 'host', 'suite.js'),
      launchArgs: [server, ...profile],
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
