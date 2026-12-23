// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Reading a resource's folder and a server's `resources` folder from disk, as the server does
// (crates/romevi-server/src/resources/catalog.rs): dot-folders, node_modules and links are
// left out; `[category]` folders hold resources, nested up to 8 deep.
import * as fs from 'fs';
import * as path from 'path';
import { FolderListing } from './findings';
import { isCategory } from './rules';

const MAX_FILES = 65_536;
const CATEGORY_DEPTH = 8;

/** The resources a server's `resources` folder has, and its `[category]` folders. */
export interface ResourceIndex {
  /** Resource names, each with the folders (relative to `resources`) that hold one by that name. */
  resources: Map<string, string[]>;
  categories: Set<string>;
}

/** Every file under `folder`, as paths relative to it with `/`. */
export function listFolder(folder: string): FolderListing {
  const files: string[] = [];
  const walk = (dir: string, relative: string, depth: number) => {
    let entries: fs.Dirent[];
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      if (entry.name.startsWith('.') || entry.name === 'node_modules' || entry.isSymbolicLink()) continue;
      const rel = relative ? `${relative}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        if (depth < 16) walk(path.join(dir, entry.name), rel, depth + 1);
      } else if (files.length < MAX_FILES) {
        files.push(rel);
      }
    }
  };
  walk(folder, '', 0);
  return { files };
}

/** The resources of a server's `resources` folder, by name, and its categories. */
export function scanResources(resourcesDir: string): ResourceIndex {
  const index: ResourceIndex = { resources: new Map(), categories: new Set() };
  const walk = (dir: string, relative: string, depth: number) => {
    let entries: fs.Dirent[];
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries.sort((a, b) => (a.name < b.name ? -1 : 1))) {
      if (entry.name.startsWith('.') || !entry.isDirectory()) continue;
      const rel = relative ? `${relative}/${entry.name}` : entry.name;
      if (isCategory(entry.name)) {
        if (depth >= CATEGORY_DEPTH) continue;
        index.categories.add(entry.name);
        walk(path.join(dir, entry.name), rel, depth + 1);
      } else {
        const folders = index.resources.get(entry.name) ?? [];
        folders.push(rel);
        index.resources.set(entry.name, folders);
      }
    }
  };
  walk(resourcesDir, '', 0);
  return index;
}

/** The server folder a file belongs to: the nearest folder at or above it with `resources`. */
export function serverFolderOf(file: string, stopAt?: string): string | undefined {
  let dir = path.dirname(file);
  for (let i = 0; i < 8; i++) {
    if (isDirectory(path.join(dir, 'resources'))) return dir;
    if (stopAt && path.resolve(dir) === path.resolve(stopAt)) break;
    const parent = path.dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return undefined;
}

/** What the first line of a server's file names, wherever the file is. */
const SCHEMA_LINE = /^#:schema\s+\S*\/schema\/server\.json\s*$/m;

/**
 * Whether a .toml file is one a server reads: it names the server's schema, or it is beside the
 * `resources` folder and the server.toml of a server (another program may have a server.toml too).
 */
export function isServerToml(file: string, text: string): boolean {
  if (SCHEMA_LINE.test(text)) return true;
  const folder = path.dirname(file);
  if (path.basename(file).toLowerCase() === 'relay.toml') return false;
  return isDirectory(path.join(folder, 'resources')) && isFile(path.join(folder, 'server.toml'));
}

/** A resource's manifest: `manifest.pluto`, or the older name `manifest.lua`. */
export const MANIFEST_PLUTO = 'manifest.pluto';
export const MANIFEST_LUA = 'manifest.lua';
export const MANIFEST_NAMES = [MANIFEST_PLUTO, MANIFEST_LUA] as const;
/** What the server says of a folder with both manifests: it does not start the resource. */
export const BOTH_MANIFESTS = 'this resource has both manifest.pluto and manifest.lua: delete one';

/** Whether a file name (not a path) is a manifest's. */
export function isManifestName(name: string): boolean {
  return (MANIFEST_NAMES as readonly string[]).includes(name);
}

export interface ManifestFile {
  /** The manifest the server reads: manifest.pluto if present, else manifest.lua. */
  file: string;
  /** Both names are in the folder (the server refuses the resource). */
  both: boolean;
}

/** The manifest of the resource folder `dir`, as the server finds it, or undefined. */
export function manifestOf(dir: string): ManifestFile | undefined {
  const pluto = isFile(path.join(dir, MANIFEST_PLUTO));
  const lua = isFile(path.join(dir, MANIFEST_LUA));
  if (!pluto && !lua) return undefined;
  return { file: path.join(dir, pluto ? MANIFEST_PLUTO : MANIFEST_LUA), both: pluto && lua };
}

/** The resource a file is in: the nearest folder at or above it with a manifest. */
export function resourceFolderOf(file: string): string | undefined {
  let dir = path.dirname(file);
  for (let i = 0; i < 16; i++) {
    if (manifestOf(dir)) return dir;
    const parent = path.dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return undefined;
}

export function isFile(p: string): boolean {
  try {
    return fs.statSync(p).isFile();
  } catch {
    return false;
  }
}

export function isDirectory(p: string): boolean {
  try {
    return fs.statSync(p).isDirectory();
  } catch {
    return false;
  }
}
