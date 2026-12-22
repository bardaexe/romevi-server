// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Shared by the unit tests: where the repository's files are, and the reference.
import * as fs from 'fs';
import * as path from 'path';
import { Reference, parseApi } from '../../src/api';
import { manifestOf } from '../../src/folders';

/** tools/vscode (npm runs the tests there). */
export const EXT = process.cwd();
/** The romevi-server checkout. */
export const REPO = path.resolve(EXT, '..', '..');
export const EXAMPLES = path.join(REPO, 'examples', 'resources');

let ref: Reference | undefined;
export function reference(): Reference {
  ref ??= parseApi(fs.readFileSync(path.join(EXT, 'data', 'api', 'romevi-api.json'), 'utf8'));
  return ref;
}

/** Every resource folder under examples/resources. */
export function exampleResources(): string[] {
  const out: string[] = [];
  const walk = (dir: string) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const full = path.join(dir, entry.name);
      if (manifestOf(full)) out.push(full);
      else walk(full);
    }
  };
  walk(EXAMPLES);
  return out;
}

/** The path of an example's manifest, whichever name it has. */
export function manifestPath(dir: string): string {
  return manifestOf(dir)!.file;
}

/** An example's file by its name without the extension: `.pluto`, else `.lua`. */
export function scriptPath(dir: string, stem: string): string {
  const pluto = path.join(dir, `${stem}.pluto`);
  return fs.existsSync(pluto) ? pluto : path.join(dir, `${stem}.lua`);
}

/** A temporary folder with these files (path → text), removed by the caller. */
export function tempTree(files: Record<string, string>): string {
  const root = fs.mkdtempSync(path.join(require('os').tmpdir(), 'romevi-test-'));
  for (const [file, text] of Object.entries(files)) {
    const full = path.join(root, file);
    fs.mkdirSync(path.dirname(full), { recursive: true });
    fs.writeFileSync(full, text);
  }
  return root;
}

/** The text a finding covers. */
export function covered(text: string, f: { start: number; end: number }): string {
  return text.slice(f.start, f.end);
}
