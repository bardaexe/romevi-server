// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The Pluto grammar the extension loads: syntaxes/pluto/Pluto.tmLanguage (pinned, never edited)
// with the unified diffs of syntaxes/pluto/patches/ applied in name order, written to
// dist/syntaxes/Pluto.tmLanguage. scripts/build.mjs calls it; the grammar test checks that the
// patches apply.
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

/** tools/vscode: npm runs the build and the tests there (a bundled test has no path of its own). */
const root = process.cwd();
export const PINNED = join(root, 'syntaxes', 'pluto', 'Pluto.tmLanguage');
export const PATCHES = join(root, 'syntaxes', 'pluto', 'patches');
export const BUILT = join(root, 'dist', 'syntaxes', 'Pluto.tmLanguage');

/** The patch files, in the order they are applied. */
export function patchFiles() {
  if (!existsSync(PATCHES)) return [];
  return readdirSync(PATCHES).filter((f) => f.endsWith('.patch')).sort();
}

/**
 * Applies one unified diff to `text`. Every hunk's context and removed lines must be there
 * exactly, at the line the hunk names: a patch that does not apply cleanly throws.
 */
export function applyPatch(text, patch, name = 'patch') {
  const eol = text.includes('\r\n') ? '\r\n' : '\n';
  const lines = text.split(eol);
  const patchLines = patch.replace(/\r\n/g, '\n').split('\n');
  let shift = 0;
  for (let i = 0; i < patchLines.length; i++) {
    const header = /^@@ -(\d+)(?:,(\d+))? \+\d+(?:,\d+)? @@/.exec(patchLines[i]);
    if (!header) continue;
    const start = Number(header[1]) - 1 + shift;
    const before = [];
    const after = [];
    for (i++; i < patchLines.length && !patchLines[i].startsWith('@@'); i++) {
      const line = patchLines[i];
      if (line.startsWith('\\')) continue;
      if (line.startsWith(' ')) {
        before.push(line.slice(1));
        after.push(line.slice(1));
      } else if (line.startsWith('-')) {
        before.push(line.slice(1));
      } else if (line.startsWith('+')) {
        after.push(line.slice(1));
      } else if (line === '' && i === patchLines.length - 1) {
        break;
      } else {
        throw new Error(`${name}: a line of a hunk that is not context, removed or added: ${JSON.stringify(line)}`);
      }
    }
    i--;
    const found = lines.slice(start, start + before.length);
    if (found.length !== before.length || found.some((line, k) => line !== before[k])) {
      throw new Error(`${name}: the hunk at line ${start + 1 - shift} does not apply`);
    }
    lines.splice(start, before.length, ...after);
    shift += after.length - before.length;
  }
  return lines.join(eol);
}

/** The pinned grammar with every patch applied. */
export function patchedGrammar() {
  let text = readFileSync(PINNED, 'utf8');
  for (const file of patchFiles()) text = applyPatch(text, readFileSync(join(PATCHES, file), 'utf8'), file);
  return text;
}

export function writeGrammar() {
  mkdirSync(dirname(BUILT), { recursive: true });
  writeFileSync(BUILT, patchedGrammar());
}
