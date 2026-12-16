// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// server.cfg lines as the server reads them (crates/romevi-server/src/config/tokenize.rs):
// words split on spaces, `"..."` and `'...'` quote, `\"` and `\\` escape inside quotes, and
// `#` or `//` start a comment. `;` is refused: one directive per line.

export interface Word {
  value: string;
  start: number;
  end: number;
  quoted: boolean;
}

export interface CfgLine {
  /** The line's number, from 0. */
  line: number;
  /** Offsets of the line in the text. */
  start: number;
  end: number;
  words: Word[];
  /** Why the line cannot be read, and where. */
  error?: { message: string; start: number; end: number };
  /** Where a comment starts, if the line has one. */
  comment?: number;
}

export function parseCfg(text: string): CfgLine[] {
  const lines: CfgLine[] = [];
  let offset = 0;
  const raw = text.split('\n');
  for (let index = 0; index < raw.length; index++) {
    let line = raw[index]!;
    const length = line.length;
    if (line.endsWith('\r')) line = line.slice(0, -1);
    lines.push(parseLine(line, index, offset));
    offset += length + 1;
  }
  return lines;
}

function parseLine(line: string, index: number, base: number): CfgLine {
  const result: CfgLine = { line: index, start: base, end: base + line.length, words: [] };
  let word = '';
  let wordStart = -1;
  let quoted: string | undefined;
  let quoteStart = -1;
  let wasQuoted = false;
  const push = (end: number) => {
    result.words.push({ value: word, start: base + wordStart, end: base + end, quoted: wasQuoted });
    word = '';
    wordStart = -1;
    wasQuoted = false;
  };
  for (let i = 0; i < line.length; i++) {
    const ch = line[i]!;
    if (quoted) {
      if (ch === quoted) {
        quoted = undefined;
      } else if (ch === '\\' && (line[i + 1] === quoted || line[i + 1] === '\\')) {
        word += line[i + 1];
        i++;
      } else {
        word += ch;
      }
      continue;
    }
    if (ch === '#' || (ch === '/' && line[i + 1] === '/')) {
      result.comment = base + i;
      if (wordStart >= 0) push(i);
      return result;
    }
    if (ch === '"' || ch === "'") {
      quoted = ch;
      quoteStart = i;
      if (wordStart < 0) wordStart = i;
      wasQuoted = true;
    } else if (ch === ' ' || ch === '\t' || ch === '\v' || ch === '\f') {
      if (wordStart >= 0) push(i);
    } else if (ch === ';') {
      result.error ??= { message: 'use one directive per line', start: base + i, end: base + i + 1 };
    } else {
      if (wordStart < 0) wordStart = i;
      word += ch;
    }
  }
  if (quoted) {
    result.error ??= { message: 'unterminated quoted value', start: base + quoteStart, end: base + line.length };
  }
  if (wordStart >= 0) push(line.length);
  return result;
}

/** The word at an offset of a line, and its index; or the index the next word would have. */
export function wordAt(line: CfgLine, offset: number): { index: number; word?: Word } {
  for (let i = 0; i < line.words.length; i++) {
    const w = line.words[i]!;
    if (offset >= w.start && offset <= w.end) return { index: i, word: w };
    if (offset < w.start) return { index: i };
  }
  return { index: line.words.length };
}
