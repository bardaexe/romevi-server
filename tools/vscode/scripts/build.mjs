// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Bundles the extension with esbuild: dist/extension.js, and the Pluto check's worker
// (dist/pluto-worker.js) with the Pluto compiler it runs (dist/libpluto.wasm and its license).
// Writes the Pluto grammar the extension loads (scripts/grammar.mjs). `--tests` also bundles
// the tests (out/test), `--production` minifies.
import * as esbuild from 'esbuild';
import { copyFileSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { writeGrammar } from './grammar.mjs';

const args = new Set(process.argv.slice(2));
const production = args.has('--production');

const common = {
  bundle: true,
  platform: 'node',
  format: 'cjs',
  target: 'node18',
  external: ['vscode'],
  sourcemap: !production,
  minify: production,
  logLevel: 'warning',
};

await esbuild.build({ ...common, entryPoints: ['src/extension.ts'], outfile: 'dist/extension.js' });
await esbuild.build({ ...common, entryPoints: ['src/pluto/worker.ts'], outfile: 'dist/pluto-worker.js' });
mkdirSync('dist', { recursive: true });
copyFileSync(join('node_modules', 'libpluto', 'libpluto.wasm'), join('dist', 'libpluto.wasm'));
copyFileSync(join('node_modules', 'libpluto', 'LICENSE'), join('dist', 'libpluto-LICENSE.txt'));
writeGrammar();

if (args.has('--tests')) {
  rmSync('out', { recursive: true, force: true });
  const unit = readdirSync('test/unit').filter((f) => f.endsWith('.test.ts')).map((f) => join('test/unit', f));
  await esbuild.build({
    ...common,
    entryPoints: [...unit, 'test/host/run.ts', 'test/host/suite.ts'],
    outdir: 'out/test',
    outbase: 'test',
    external: ['vscode', '@vscode/test-electron'],
    sourcemap: true,
    minify: false,
  });
}
