// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// A manifest (manifest.pluto or manifest.lua) as the editor sees it: each key the manifest
// calls, where, and what it gives. The server runs the manifest as Pluto in compatible mode
// (crates/romevi-script/src/manifest/); a manifest is a list of calls
// (`scripts { 'server.pluto' }`, `files { ... }`), which is what is read here.
import { isManifestName } from '../folders';
import { Token, tokenize } from '../lua/tokens';

/** One value given to a key: a quoted name, a list of them, or something else. */
export interface ManifestValue {
  kind: 'string' | 'list' | 'other';
  start: number;
  end: number;
  /** The quoted names: the string itself, or a list's strings. */
  strings: Token[];
  /** For `other` and for lists with entries that are not strings: what it is. */
  others: Token[];
}

export interface ManifestCall {
  key: string;
  keyStart: number;
  keyEnd: number;
  values: ManifestValue[];
}

export interface ParsedManifest {
  tokens: Token[];
  calls: ManifestCall[];
}

/** Tokens that cannot come right before a key at the start of a statement. */
const NOT_A_STATEMENT = new Set(['.', ':', '=', ',', '(', '{', '[', 'local', 'function', 'return', '..', '+', '-', '*', '/', 'and', 'or', 'not', '==', '~=', '<', '>', '<=', '>=']);

export function parseManifest(text: string): ParsedManifest {
  // The manifest is read in compatible mode: Pluto's keywords are plain names in it.
  const tokens = tokenize(text, { compatible: true });
  const calls: ManifestCall[] = [];
  let i = 0;
  while (i < tokens.length) {
    const t = tokens[i]!;
    const prev = tokens[i - 1];
    const startsStatement = !prev || !NOT_A_STATEMENT.has(prev.value) || prev.kind === 'string';
    const next = tokens[i + 1];
    if (
      t.kind === 'name' &&
      startsStatement &&
      next &&
      (next.kind === 'string' || next.value === '{' || next.value === '(')
    ) {
      const call: ManifestCall = { key: t.value, keyStart: t.start, keyEnd: t.end, values: [] };
      let j = i + 1;
      // A call, then more calls on what it returns: `data_file 'X' 'y'`, `key('a')('b')`.
      for (;;) {
        const u = tokens[j];
        if (!u) break;
        if (u.kind === 'string') {
          call.values.push({ kind: 'string', start: u.start, end: u.end, strings: [u], others: [] });
          j++;
        } else if (u.value === '{') {
          const [value, after] = readTable(tokens, j);
          call.values.push(value);
          j = after;
        } else if (u.value === '(') {
          j = readArguments(tokens, j, call.values);
        } else {
          break;
        }
      }
      calls.push(call);
      i = j;
      continue;
    }
    i++;
  }
  return { tokens, calls };
}

/** A `{ ... }` at `open`: its strings, and the index after its `}`. */
function readTable(tokens: Token[], open: number): [ManifestValue, number] {
  const value: ManifestValue = { kind: 'list', start: tokens[open]!.start, end: tokens[open]!.end, strings: [], others: [] };
  let depth = 0;
  let j = open;
  for (; j < tokens.length; j++) {
    const u = tokens[j]!;
    if (u.kind === 'symbol' && (u.value === '{' || u.value === '(' || u.value === '[')) {
      if (depth === 1) value.others.push(u);
      depth++;
    } else if (u.kind === 'symbol' && (u.value === '}' || u.value === ')' || u.value === ']')) {
      depth--;
      if (depth === 0) {
        value.end = u.end;
        return [value, j + 1];
      }
    } else if (depth === 1 && u.kind === 'string') {
      // `{ 'a', 'b' }`; a string used as a key or in an expression is still a string here.
      value.strings.push(u);
    } else if (depth === 1 && !(u.kind === 'symbol' && (u.value === ',' || u.value === ';'))) {
      value.others.push(u);
    }
    value.end = u.end;
  }
  return [value, j];
}

/** `( a, b )` at `open`: each argument as a value; returns the index after `)`. */
function readArguments(tokens: Token[], open: number, into: ManifestValue[]): number {
  let j = open + 1;
  while (j < tokens.length) {
    const u = tokens[j]!;
    if (u.kind === 'symbol' && u.value === ')') return j + 1;
    if (u.kind === 'symbol' && u.value === ',') {
      j++;
      continue;
    }
    if (u.kind === 'string') {
      into.push({ kind: 'string', start: u.start, end: u.end, strings: [u], others: [] });
      j++;
    } else if (u.value === '{') {
      const [value, after] = readTable(tokens, j);
      into.push(value);
      j = after;
    } else {
      // Anything else up to the next `,` or `)` at this depth.
      const value: ManifestValue = { kind: 'other', start: u.start, end: u.end, strings: [], others: [] };
      let depth = 0;
      while (j < tokens.length) {
        const w = tokens[j]!;
        if (w.kind === 'symbol' && (w.value === '(' || w.value === '{' || w.value === '[')) depth++;
        else if (w.kind === 'symbol' && (w.value === ')' || w.value === '}' || w.value === ']')) {
          if (depth === 0) break;
          depth--;
        } else if (w.kind === 'symbol' && w.value === ',' && depth === 0) break;
        value.others.push(w);
        value.end = w.end;
        j++;
      }
      into.push(value);
    }
  }
  return j;
}

/** The lists a manifest names, by the list's plural name. */
export interface ManifestLists {
  scripts: string[];
  files: string[];
  dependencies: string[];
  maps: string[];
  ui_page?: string;
  ui_sites: string[];
  /** `compatible_mode 'on'`: Pluto's keywords are plain names in every script. */
  compatibleMode: boolean;
}

const SINGULAR: Record<string, keyof ManifestLists> = {
  script: 'scripts',
  scripts: 'scripts',
  file: 'files',
  files: 'files',
  dependency: 'dependencies',
  dependencies: 'dependencies',
  ui_site: 'ui_sites',
  ui_sites: 'ui_sites',
  map: 'maps',
  maps: 'maps',
};

/** The manifest key that turns Pluto's compatible mode on, and its values. */
export const COMPATIBLE_MODE = 'compatible_mode';
export const COMPATIBLE_VALUES = ['on', 'off'];

/** What a parsed manifest lists, without checking it. */
export function manifestLists(parsed: ParsedManifest): ManifestLists {
  const lists: ManifestLists = {
    scripts: [],
    files: [],
    dependencies: [],
    maps: [],
    ui_sites: [],
    compatibleMode: false,
  };
  for (const call of parsed.calls) {
    const list = SINGULAR[call.key];
    if (list) {
      const into = lists[list] as string[];
      for (const value of call.values) for (const s of value.strings) into.push(s.value);
    } else if (call.key === 'ui_page') {
      const first = call.values[0]?.strings[0];
      if (first && lists.ui_page === undefined) lists.ui_page = first.value;
    } else if (call.key === COMPATIBLE_MODE) {
      lists.compatibleMode = call.values[0]?.strings[0]?.value === 'on';
    }
  }
  return lists;
}

export type ScriptKind = 'server' | 'manifest' | 'other';

/** What a file of the resource is, by its path relative to the resource's folder. */
export function scriptKind(lists: ManifestLists, relative: string, caseInsensitive: boolean): ScriptKind {
  const norm = (p: string) => {
    const s = p.replace(/\\/g, '/').replace(/^\.\//, '');
    return caseInsensitive ? s.toLowerCase() : s;
  };
  const path = norm(relative);
  if (isManifestName(path)) return 'manifest';
  const has = (list: string[]) => list.some((p) => norm(p) === path);
  if (has(lists.scripts)) return 'server';
  return 'other';
}
