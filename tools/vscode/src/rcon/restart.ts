// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Which saved file restarts which resource, and when. Without VS Code, so the tests use it too.
import * as path from 'path';
import { resourceFolderOf } from '../folders';
import { ServerResource } from './protocol';

/** Notes beside a resource's files: saving one restarts nothing. */
const NOTES = new Set(['.md']);

/** The resource a saved file belongs to and is part of, by name; undefined for any other file. */
export function resourceToRestart(file: string): string | undefined {
  const folder = resourceFolderOf(file);
  if (!folder) return undefined;
  const parts = path.relative(folder, file).split(path.sep);
  if (parts.some((part) => part.startsWith('.') || part === 'node_modules')) return undefined;
  if (NOTES.has(path.extname(file).toLowerCase())) return undefined;
  return path.basename(folder);
}

/** What to do with a changed resource, by what the server says of it. */
export type Plan = { restart: string } | { leave: string };

/** Only what the server has, and what the owner did not stop, is restarted. */
export function planFor(name: string, resources: readonly ServerResource[]): Plan {
  const known = resources.find((resource) => resource.name === name);
  if (!known) return { leave: `The server has no resource ${name}: is this another server's folder?` };
  if (known.state === 'stopped') return { leave: `${name} is stopped on the server and stays so.` };
  return { restart: name };
}
