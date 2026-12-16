// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// Bundles the extension with esbuild: dist/extension.js. `--tests` also bundles the tests
// (out/test), `--production` minifies.
import * as esbuild from 'esbuild';
import { readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';

const args = new Set(process.argv.slice(2));
const production = args.has('--production');

await esbuild.build({
  entryPoints: ['src/extension.ts'],
  bundle: true,
  outfile: 'dist/extension.js',
  platform: 'node',
  format: 'cjs',
  target: 'node18',
  external: ['vscode'],
  sourcemap: !production,
  minify: production,
  logLevel: 'warning',
});

if (args.has('--tests')) {
  rmSync('out', { recursive: true, force: true });
  const unit = readdirSync('test/unit').filter((f) => f.endsWith('.test.ts')).map((f) => join('test/unit', f));
  await esbuild.build({
    entryPoints: [...unit, 'test/host/run.ts', 'test/host/suite.ts'],
    bundle: true,
    outdir: 'out/test',
    outbase: 'test',
    platform: 'node',
    format: 'cjs',
    target: 'node18',
    external: ['vscode', '@vscode/test-electron'],
    sourcemap: true,
    logLevel: 'warning',
  });
}
