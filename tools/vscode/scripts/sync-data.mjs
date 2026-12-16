// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// Copies romevi-server's docs/api (the generated reference and LuaLS definition files) into
// the extension's data/api, so the package carries the reference of the code it was built
// with. `npm run package` runs it; test/unit/data.test.ts fails when the copy is stale.
import { cpSync, existsSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const source = resolve(here, '..', '..', '..', 'docs', 'api');
const target = resolve(here, '..', 'data', 'api');

if (!existsSync(join(source, 'romevi-api.json'))) {
  console.error(`no ${join(source, 'romevi-api.json')}: run this from tools/vscode of a romevi-server checkout`);
  process.exit(1);
}
rmSync(target, { recursive: true, force: true });
cpSync(source, target, { recursive: true });
console.log(`copied ${source} to ${target}`);
await import("./make-grammar.mjs");
