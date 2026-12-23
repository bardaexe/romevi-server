// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The two lists of a server's .toml file whose entries name something on disk: `include`, above
// the first table, and `start` under [resources]. Everything else is the TOML extension's, from
// the server's schema. A scanner, not a parser: a file with a mistake in it still gives what can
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

export interface ServerLists {
  include?: List;
  start?: List;
}

const INCLUDE = 'include';
const START = 'resources.start';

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

/** The list that begins at `at` (a `[`); the texts of lists inside it are not its own. */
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
      if (c === '[') depth++;
      if (c === ']') depth--;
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

/** The lists of a server's file. */
export function scan(text: string): ServerLists {
  const lists: ServerLists = {};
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
      const key = readKey(text, i);
      const name = table ? `${table}.${key.name}` : key.name;
      i = key.end;
      if (text[i] !== '=') {
        // Not a key: the rest of the line says nothing here.
        i = skipComment(text, Math.max(i, key.end));
        continue;
      }
      i++;
      while (text[i] === ' ' || text[i] === '\t') i++;
      if (text[i] === '[') {
        const list = readList(text, i);
        if (name === INCLUDE) lists.include = list;
        if (name === START) lists.start = list;
        i = list.end;
      } else if (text[i] === '"' || text[i] === "'") {
        i = Math.max(readString(text, i).end, i + 1);
      } else {
        i = skipComment(text, i);
      }
    }
  }
  return lists;
}

/** The entry of `list` that offset `at` is in, its quotes included. */
export function entryAt(list: List | undefined, at: number): Entry | undefined {
  return list?.entries.find((entry) => at > entry.start && at <= entry.end);
}
