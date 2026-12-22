// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// A Pluto tokenizer good enough for the editor: it never throws, and an unfinished string or
// comment (as while typing) runs to the end of its line or of the text. Pluto's own words and
// operators come from data/pluto-tokens.json, the list the server's lexer uses too.
import plutoTokens from '../../data/pluto-tokens.json';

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
  /** For a string: Pluto's `$"text {expression}"`; its value is its source text. */
  interpolated?: boolean;
}

const LUA_KEYWORDS = [
  'and', 'break', 'do', 'else', 'elseif', 'end', 'false', 'for', 'function', 'goto', 'if', 'in',
  'local', 'nil', 'not', 'or', 'repeat', 'return', 'then', 'true', 'until', 'while',
];

/** Pluto's keywords that compatible mode turns into plain names. */
export const PLUTO_KEYWORDS: readonly string[] = plutoTokens.keywords;

/** The words that open a block closed by `end` (or `until`), compatible mode aside. */
export const BLOCK_OPENERS: readonly string[] = plutoTokens.blockOpeners;

/**
 * Keywords in every mode: Lua's, `pluto_use`, and the `pluto_` form of each of Pluto's own
 * (`pluto_class`), which compatible mode leaves in place.
 */
const ALWAYS = new Set([...LUA_KEYWORDS, 'pluto_use', ...PLUTO_KEYWORDS.map((k) => `pluto_${k}`)]);
const PLUTO_ONLY = new Set(PLUTO_KEYWORDS);

/** Every symbol of more than one character, longest first: Lua's and Pluto's. */
const SYMBOLS = [...new Set([...plutoTokens.operators, '...', '..', '==', '~=', '<=', '>=', '<<', '>>', '//', '::'])].sort(
  (a, b) => b.length - a.length,
);

export interface TokenizeOptions {
  /** Comments as tokens too. */
  keepComments?: boolean;
  /** Pluto's compatible mode: `class`, `switch`, ... are plain names. */
  compatible?: boolean;
}

/** A keyword's `pluto_` form names the keyword itself (`pluto_class` is `class`). */
export function keywordOf(value: string): string {
  return value.startsWith('pluto_') && PLUTO_ONLY.has(value.slice('pluto_'.length)) ? value.slice('pluto_'.length) : value;
}

function isNameStart(c: string): boolean {
  return /[A-Za-z_]/.test(c) || c.charCodeAt(0) >= 0x80;
}

function isNameChar(c: string): boolean {
  return /[A-Za-z0-9_]/.test(c) || c.charCodeAt(0) >= 0x80;
}

/** A numeral: Lua's, with Pluto's `_` separators and `0b` / `0o` prefixes. */
const NUMERAL = /^(0[xX][0-9a-fA-F_]*(\.[0-9a-fA-F_]*)?([pP][+-]?[0-9_]+)?|0[bB][01_]*|0[oO][0-7_]*|[0-9][0-9_]*\.?[0-9_]*([eE][+-]?[0-9_]+)?|\.[0-9][0-9_]*([eE][+-]?[0-9_]+)?)/;
/** How far a numeral is looked for. */
const NUMERAL_WINDOW = 64;

function longBracket(text: string, at: number): number | undefined {
  // `[`, then `=`*, then `[`: the level (number of `=`), or undefined.
  if (text[at] !== '[') return undefined;
  let i = at + 1;
  while (text[i] === '=') i++;
  return text[i] === '[' ? i - at - 1 : undefined;
}

const ESCAPES: Record<string, string> = { n: '\n', t: '\t', r: '\r', a: '\x07', b: '\b', f: '\f', v: '\v', '\\': '\\', '"': '"', "'": "'", '\n': '\n' };

export function tokenize(text: string, options: TokenizeOptions = {}): Token[] {
  const keepComments = options.keepComments ?? false;
  const keywords = options.compatible ? ALWAYS : new Set([...ALWAYS, ...PLUTO_ONLY]);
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
    if (c === '$' && (text[i + 1] === '"' || text[i + 1] === "'")) {
      const end = interpolatedEnd(text, i + 2, text[i + 1]!);
      const closed = text[end - 1] === text[i + 1] && end - 1 > i + 1;
      tokens.push({ kind: 'string', value: text.slice(i, end), start: i, end, contentStart: i + 2, contentEnd: closed ? end - 1 : end, closed, interpolated: true });
      i = end;
      continue;
    }
    if (isNameStart(c)) {
      let j = i + 1;
      while (j < n && isNameChar(text[j]!)) j++;
      const word = text.slice(i, j);
      tokens.push({ kind: keywords.has(word) ? 'keyword' : 'name', value: word, start: i, end: j });
      i = j;
      continue;
    }
    if (/[0-9]/.test(c) || (c === '.' && /[0-9]/.test(text[i + 1] ?? ''))) {
      const m = NUMERAL.exec(text.slice(i, i + NUMERAL_WINDOW));
      const len = Math.max(1, m?.[0].length ?? 0);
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
 * Where an interpolated string that opened just before `from` ends (after its closing quote):
 * a `{` starts code, which runs to the first `}` outside a string, as Pluto's lexer reads it.
 * An unfinished one ends at its line's end.
 */
function interpolatedEnd(text: string, from: number, quote: string): number {
  let j = from;
  while (j < text.length) {
    const d = text[j]!;
    if (d === quote) return j + 1;
    if (d === '\n') return j;
    if (d === '\\') {
      j += 2;
      continue;
    }
    if (d === '{') {
      j++;
      while (j < text.length && text[j] !== '}' && text[j] !== '\n') {
        const e = text[j]!;
        if (e === '"' || e === "'") {
          j++;
          while (j < text.length && text[j] !== e && text[j] !== '\n') j += text[j] === '\\' ? 2 : 1;
        }
        j++;
      }
      if (text[j] === '}') j++;
      continue;
    }
    j++;
  }
  return j;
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
