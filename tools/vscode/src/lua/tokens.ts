// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// A Lua 5.4 tokenizer good enough for the editor: it never throws, and an unfinished string
// or comment (as while typing) runs to the end of its line or of the text.

export type TokenKind = 'name' | 'keyword' | 'string' | 'number' | 'symbol' | 'comment';

export interface Token {
  kind: TokenKind;
  /** The token's text; for a string, its value with escapes resolved. */
  value: string;
  /** Offsets in the text: [start, end). */
  start: number;
  end: number;
  /** For a string: where its contents are, inside the quotes. */
  contentStart?: number;
  contentEnd?: number;
  /** For a string: whether it was closed. */
  closed?: boolean;
}

const KEYWORDS = new Set([
  'and', 'break', 'do', 'else', 'elseif', 'end', 'false', 'for', 'function', 'goto', 'if', 'in',
  'local', 'nil', 'not', 'or', 'repeat', 'return', 'then', 'true', 'until', 'while',
]);

const SYMBOLS = ['...', '..', '==', '~=', '<=', '>=', '<<', '>>', '//', '::'];

function longBracket(text: string, at: number): number | undefined {
  // `[`, then `=`*, then `[`: the level (number of `=`), or undefined.
  if (text[at] !== '[') return undefined;
  let i = at + 1;
  while (text[i] === '=') i++;
  return text[i] === '[' ? i - at - 1 : undefined;
}

const ESCAPES: Record<string, string> = { n: '\n', t: '\t', r: '\r', a: '\x07', b: '\b', f: '\f', v: '\v', '\\': '\\', '"': '"', "'": "'", '\n': '\n' };

export function tokenize(text: string, keepComments = false): Token[] {
  const tokens: Token[] = [];
  const n = text.length;
  let i = 0;
  while (i < n) {
    const c = text[i]!;
    if (c === ' ' || c === '\t' || c === '\r' || c === '\n' || c === '\f' || c === '\v') {
      i++;
      continue;
    }
    if (c === '-' && text[i + 1] === '-') {
      const start = i;
      const level = longBracket(text, i + 2);
      if (level !== undefined) {
        const close = ']' + '='.repeat(level) + ']';
        const found = text.indexOf(close, i + 4 + level);
        i = found < 0 ? n : found + close.length;
      } else {
        const eol = text.indexOf('\n', i);
        i = eol < 0 ? n : eol;
      }
      if (keepComments) tokens.push({ kind: 'comment', value: text.slice(start, i), start, end: i });
      continue;
    }
    if (c === '"' || c === "'") {
      const start = i;
      let value = '';
      let j = i + 1;
      let closed = false;
      while (j < n) {
        const d = text[j]!;
        if (d === c) {
          closed = true;
          break;
        }
        if (d === '\n') break;
        if (d === '\\' && j + 1 < n) {
          const e = text[j + 1]!;
          if (e in ESCAPES) {
            value += ESCAPES[e];
            j += 2;
          } else if (e === 'z') {
            j += 2;
            while (j < n && /\s/.test(text[j]!)) j++;
          } else if (e === 'x') {
            value += String.fromCharCode(parseInt(text.slice(j + 2, j + 4), 16) || 0);
            j += 4;
          } else if (/[0-9]/.test(e)) {
            const m = /^[0-9]{1,3}/.exec(text.slice(j + 1))!;
            value += String.fromCharCode(Number(m[0]));
            j += 1 + m[0].length;
          } else {
            value += e;
            j += 2;
          }
          continue;
        }
        value += d;
        j++;
      }
      const end = closed ? j + 1 : j;
      tokens.push({ kind: 'string', value, start, end, contentStart: start + 1, contentEnd: j, closed });
      i = end;
      continue;
    }
    if (c === '[') {
      const level = longBracket(text, i);
      if (level !== undefined) {
        const start = i;
        const open = 2 + level;
        const close = ']' + '='.repeat(level) + ']';
        const found = text.indexOf(close, i + open);
        let contentStart = i + open;
        if (text[contentStart] === '\r') contentStart++;
        if (text[contentStart] === '\n') contentStart++;
        const contentEnd = found < 0 ? n : found;
        const end = found < 0 ? n : found + close.length;
        tokens.push({
          kind: 'string',
          value: text.slice(contentStart, contentEnd),
          start,
          end,
          contentStart,
          contentEnd,
          closed: found >= 0,
        });
        i = end;
        continue;
      }
    }
    if (/[A-Za-z_]/.test(c)) {
      let j = i + 1;
      while (j < n && /[A-Za-z0-9_]/.test(text[j]!)) j++;
      const word = text.slice(i, j);
      tokens.push({ kind: KEYWORDS.has(word) ? 'keyword' : 'name', value: word, start: i, end: j });
      i = j;
      continue;
    }
    if (/[0-9]/.test(c) || (c === '.' && /[0-9]/.test(text[i + 1] ?? ''))) {
      const m = /^(0[xX][0-9a-fA-F]*(\.[0-9a-fA-F]*)?([pP][+-]?[0-9]+)?|[0-9]*\.?[0-9]*([eE][+-]?[0-9]+)?)/.exec(text.slice(i, i + 64))!;
      const len = Math.max(1, m[0].length);
      tokens.push({ kind: 'number', value: text.slice(i, i + len), start: i, end: i + len });
      i += len;
      continue;
    }
    const symbol = SYMBOLS.find((s) => text.startsWith(s, i)) ?? c;
    tokens.push({ kind: 'symbol', value: symbol, start: i, end: i + symbol.length });
    i += symbol.length;
  }
  return tokens;
}

/**
 * The token the offset is in or just after (a word being typed), or an unclosed string it is
 * in. A closed string counts only before its closing quote.
 */
export function tokenAt(tokens: Token[], offset: number): Token | undefined {
  let lo = 0;
  let hi = tokens.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (tokens[mid]!.start < offset) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  if (found < 0) return undefined;
  const t = tokens[found]!;
  if (offset < t.end) return t;
  if (offset === t.end && t.kind !== 'symbol' && !(t.kind === 'string' && t.closed)) return t;
  return undefined;
}
