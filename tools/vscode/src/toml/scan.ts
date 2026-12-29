// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The keys of a .toml file with where they are, and what of a server's files names something on
// disk: `include`, above the first table, `start` under [resources], and the `path` of a mod.
// Everything else is the TOML extension's, from the schemas. A scanner, not a parser: a file with a mistake in it still gives what can
// be read.

/** One text in quotes: its value and where it is, the quotes included. */
export interface Entry {
  value: string;
  start: number;
  end: number;
}

export interface List {
  entries: Entry[];
  /** From the `[` to the `]`, or to the end of the text when it is not closed. */
  start: number;
  end: number;
}

/** One key and what it is given: a list, a text, or the word that is there (`true`, `5`). */
export interface Key {
  /** The table it is in, '' above the first. */
  table: string;
  name: string;
  start: number;
  end: number;
  list?: List;
  text?: Entry;
  word?: string;
}

export interface ServerLists {
  include?: List;
  start?: List;
  /** The `path` of each `[mod.<name>]` in mods.toml: files of the owner's own. */
  modFiles: Entry[];
}

/** The tables of mods.toml that name a mod. */
const MOD_TABLE = 'mod.';

const ESCAPES: Record<string, string> = { b: '\b', t: '\t', n: '\n', f: '\f', r: '\r', e: '\x1b', '"': '"', '\\': '\\' };

/** The string that begins at `at` (a quote), on one line or, with three quotes, on several. */
function readString(text: string, at: number): Entry {
  const quote = text[at]!;
  const triple = text.startsWith(quote.repeat(3), at);
  const close = triple ? quote.repeat(3) : quote;
  let value = '';
  let i = at + close.length;
  while (i < text.length && !text.startsWith(close, i)) {
    const c = text[i]!;
    if (!triple && c === '\n') return { value, start: at, end: i };
    if (quote === '"' && c === '\\') {
      const next = text[i + 1] ?? '';
      const digits = next === 'u' ? 4 : next === 'U' ? 8 : 0;
      const code = digits ? Number.parseInt(text.slice(i + 2, i + 2 + digits), 16) : NaN;
      value += Number.isNaN(code) || code > 0x10ffff ? (ESCAPES[next] ?? '') : String.fromCodePoint(code);
      i += 2 + digits;
      continue;
    }
    value += c;
    i++;
  }
  return { value, start: at, end: Math.min(text.length, i + close.length) };
}

function skipComment(text: string, at: number): number {
  const end = text.indexOf('\n', at);
  return end < 0 ? text.length : end;
}

/** The list that begins at `at` (a `[`); the texts of lists and tables inside it are not its own. */
function readList(text: string, at: number): List {
  const entries: Entry[] = [];
  let depth = 0;
  let i = at;
  while (i < text.length) {
    const c = text[i]!;
    if (c === '#') i = skipComment(text, i);
    else if (c === '"' || c === "'") {
      const entry = readString(text, i);
      if (depth === 1) entries.push(entry);
      i = Math.max(entry.end, i + 1);
    } else {
      if (c === '[' || c === '{') depth++;
      if (c === ']' || c === '}') depth--;
      i++;
      if (depth === 0) return { entries, start: at, end: i };
    }
  }
  return { entries, start: at, end: text.length };
}

/** A key's parts joined by dots, from `at`, and where they end. */
function readKey(text: string, at: number): { name: string; end: number } {
  const parts: string[] = [];
  let i = at;
  for (;;) {
    while (text[i] === ' ' || text[i] === '\t') i++;
    if (text[i] === '"' || text[i] === "'") {
      const part = readString(text, i);
      parts.push(part.value);
      i = part.end;
    } else {
      const bare = /[A-Za-z0-9_-]*/y;
      bare.lastIndex = i;
      const part = bare.exec(text)![0];
      parts.push(part);
      i += part.length;
    }
    while (text[i] === ' ' || text[i] === '\t') i++;
    if (text[i] !== '.') return { name: parts.join('.'), end: i };
    i++;
  }
}

/** What follows a key's `=`, from `at`, and where it ends. */
function readValue(text: string, at: number): Pick<Key, 'list' | 'text' | 'word'> & { after: number } {
  if (text[at] === '[') {
    const list = readList(text, at);
    return { list, after: list.end };
  }
  if (text[at] === '"' || text[at] === "'") {
    const entry = readString(text, at);
    return { text: entry, after: Math.max(entry.end, at + 1) };
  }
  const word = /[^\s#]*/y;
  word.lastIndex = at;
  return { word: word.exec(text)![0], after: skipComment(text, at) };
}

/** Every key of the file, in the order written. */
export function readKeys(text: string): Key[] {
  const keys: Key[] = [];
  let table = '';
  let i = 0;
  while (i < text.length) {
    const c = text[i]!;
    if (/\s/.test(c)) i++;
    else if (c === '#') i = skipComment(text, i);
    else if (c === '[') {
      table = readKey(text, i + (text[i + 1] === '[' ? 2 : 1)).name;
      i = skipComment(text, i);
    } else {
      const { name, end } = readKey(text, i);
      if (text[end] !== '=') {
        // Not a key: the rest of the line says nothing here.
        i = skipComment(text, Math.max(i, end));
        continue;
      }
      const written = text.slice(i, end).trimEnd().length;
      let at = end + 1;
      while (text[at] === ' ' || text[at] === '\t') at++;
      const { after, ...value } = readValue(text, at);
      keys.push({ table, name, start: i, end: i + written, ...value });
      i = after;
    }
  }
  return keys;
}

/** The lists of a server's file. */
export function scan(text: string): ServerLists {
  const lists: ServerLists = { modFiles: [] };
  for (const { table, name, list, text: value } of readKeys(text)) {
    const full = table ? `${table}.${name}` : name;
    if (list && full === 'include') lists.include = list;
    if (list && full === 'resources.start') lists.start = list;
    if (value && table.startsWith(MOD_TABLE) && name === 'path') lists.modFiles.push(value);
  }
  return lists;
}

/** The entry of `list` that offset `at` is in, its quotes included. */
export function entryAt(list: List | undefined, at: number): Entry | undefined {
  return list?.entries.find((entry) => at > entry.start && at <= entry.end);
}

/** What is between the quotes of `entry`, also while the closing one is not typed yet. */
export function inside(text: string, entry: Entry): { start: number; end: number } {
  const closed = entry.end > entry.start + 1 && /["']/.test(text[entry.end - 1] ?? '');
  return { start: entry.start + 1, end: closed ? entry.end - 1 : entry.end };
}
