// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// A manifest (manifest.toml) as the editor sees it: what its lists name. The server reads it
// with crates/romevi-script/src/manifest/.
import { Key, readKeys } from '../toml/scan';

/** The lists a manifest names. */
export interface ManifestLists {
  scripts: string[];
  /** `compatible_mode = true`: Pluto's keywords are plain names in every script. */
  compatibleMode: boolean;
}

/** The manifest key that turns Pluto's compatible mode on. */
const COMPATIBLE_MODE = 'compatible_mode';

/** The keys of a manifest itself, not of its tables. */
export function ownKeys(keys: Key[]): Key[] {
  return keys.filter((key) => key.table === '');
}

/** What a manifest's text lists, without checking it. */
export function manifestLists(text: string): ManifestLists {
  const own = ownKeys(readKeys(text));
  const named = (name: string) => own.find((key) => key.name === name);
  return {
    scripts: (named('scripts')?.list?.entries ?? []).map((entry) => entry.value),
    compatibleMode: named(COMPATIBLE_MODE)?.word === 'true',
  };
}

export type ScriptKind = 'server' | 'other';

/** What a file of the resource is, by its path relative to the resource's folder. */
export function scriptKind(lists: ManifestLists, relative: string, caseInsensitive: boolean): ScriptKind {
  const norm = (p: string) => {
    const s = p.replace(/\\/g, '/').replace(/^\.\//, '');
    return caseInsensitive ? s.toLowerCase() : s;
  };
  const path = norm(relative);
  return lists.scripts.some((script) => norm(script) === path) ? 'server' : 'other';
}
