// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// What the editor needs to know about a script's shape: where in-game function bodies are,
// and which call (and which argument of it) a position is in.
import { BLOCK_OPENERS, Token, keywordOf } from './tokens';

export interface Range {
  start: number;
  end: number;
}

/**
 * The bodies of in-game functions: `InGameFunction(function(...) <body> end)` from just after
 * the parameter list to the `end` that closes the function, and Pluto's lambda
 * `InGameFunction(|...| -> <body>)` from just after `->` to the `)` that closes the call (or,
 * for `|...| -> do ... end`, to its `end`). While it is typed, a body runs to the end of the
 * text.
 */
export function inGameBodies(tokens: Token[], textLength: number): Range[] {
  const bodies: Range[] = [];
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]!;
    if (t.kind !== 'name' || t.value !== 'InGameFunction') continue;
    const before = tokens[i - 1];
    if (before && before.kind === 'symbol' && (before.value === '.' || before.value === ':')) continue;
    if (tokens[i + 1]?.value !== '(') continue;
    const body = tokens[i + 2]?.value === 'function' ? functionBody(tokens, i + 2, textLength) : lambdaBody(tokens, i + 2, textLength);
    if (body) bodies.push(body);
  }
  return bodies;
}

/** `function [name](...) <body> end` starting at `at`. */
function functionBody(tokens: Token[], at: number, textLength: number): Range | undefined {
  let j = at + 1;
  if (tokens[j]?.kind === 'name') j++;
  if (tokens[j]?.value !== '(') return undefined;
  while (j < tokens.length && tokens[j]!.value !== ')') j++;
  const paramsEnd = tokens[j];
  if (!paramsEnd) return undefined;
  const end = blockEnd(tokens, j + 1);
  return { start: paramsEnd.end, end: end === undefined ? textLength : tokens[end]!.start };
}

/** `|...| -> <expression>` or `|...| -> do <body> end` starting at `at` (`|` or `||`). */
function lambdaBody(tokens: Token[], at: number, textLength: number): Range | undefined {
  let j = at;
  if (tokens[j]?.value === '|') {
    for (j++; j < tokens.length && tokens[j]!.value !== '|'; j++) {
      if (tokens[j]!.value === ')' || tokens[j]!.kind === 'keyword') return undefined;
    }
  } else if (tokens[j]?.value !== '||') {
    return undefined;
  }
  const arrow = tokens[j + 1];
  if (arrow?.value !== '->') return undefined;
  if (tokens[j + 2]?.value === 'do') {
    const end = blockEnd(tokens, j + 3);
    return { start: tokens[j + 2]!.end, end: end === undefined ? textLength : tokens[end]!.start };
  }
  // An expression: up to the `,` or `)` that ends the call's argument.
  let depth = 0;
  for (let k = j + 2; k < tokens.length; k++) {
    const u = tokens[k]!;
    if (u.kind !== 'symbol' && u.kind !== 'keyword') continue;
    if (u.value === '(' || u.value === '{' || u.value === '[') depth++;
    else if (u.value === ')' || u.value === '}' || u.value === ']') {
      if (depth === 0) return { start: arrow.end, end: u.start };
      depth--;
    } else if (u.value === ',' && depth === 0) return { start: arrow.end, end: u.start };
    else if (isBlockWord(tokens, k) && BLOCK_STARTS.has(keywordOf(u.value))) {
      const end = blockEnd(tokens, k + 1);
      if (end === undefined) return { start: arrow.end, end: textLength };
      k = end;
    }
  }
  return { start: arrow.end, end: textLength };
}

/** Words that open a block: Pluto's list, in their `pluto_` forms too. */
const BLOCK_STARTS = new Set(BLOCK_OPENERS.filter((w) => w !== 'begin' && w !== 'do'));

/** The words of a `class` or `enum` header before its optional `begin` or `do`. */
const HEADER_WORDS = new Set(['extends', 'class']);

/**
 * The index of the `end` (or `until`) that closes a block opened just before `from`. Counted as
 * Pluto's own class scanner counts them: `function`, `if`, `switch`, `class`, `enum` and
 * `repeat` open a block; a `do` opens one unless it is the opener an `if`, `elseif`, `switch`,
 * `class` or `enum` header was waiting for (`if x do`, `switch x do`, `enum E begin`); `while`
 * and `for` open nothing themselves (their `do` does). A keyword after `.` or `:` or before `=`
 * is a field's name. Compatible mode's plain names are not keywords and open nothing.
 */
export function blockEnd(tokens: Token[], from: number): number | undefined {
  let depth = 1;
  let expectOpener = false;
  for (let k = from; k < tokens.length; k++) {
    const t = tokens[k]!;
    if (!isBlockWord(tokens, k)) continue;
    const word = keywordOf(t.value);
    switch (word) {
      case 'function':
      case 'repeat':
        depth++;
        break;
      case 'if':
      case 'switch':
        depth++;
        expectOpener = true;
        break;
      case 'elseif':
        expectOpener = true;
        break;
      case 'class':
      case 'enum': {
        depth++;
        // `enum class Name`: one block. A header's own `begin` or `do` opens nothing more.
        let j = k + 1;
        while (tokens[j] && (tokens[j]!.kind === 'name' || tokens[j]!.value === '.' || HEADER_WORDS.has(keywordOf(tokens[j]!.value)))) {
          if (tokens[j]!.value === 'begin') break;
          j++;
        }
        if (tokens[j]?.value === 'begin' || tokens[j]?.value === 'do') j++;
        k = j - 1;
        break;
      }
      case 'then':
        expectOpener = false;
        break;
      case 'do':
        if (expectOpener) expectOpener = false;
        else depth++;
        break;
      case 'end':
      case 'until':
        depth--;
        if (depth === 0) return k;
        break;
    }
  }
  return undefined;
}

/**
 * Whether the keyword at `k` is one of the block's words, not a name: a field (`t.end`,
 * `{ end = 1 }`) or a method (`obj:new(...)`). After `case 1:` a keyword is a statement.
 */
function isBlockWord(tokens: Token[], k: number): boolean {
  const t = tokens[k]!;
  if (t.kind !== 'keyword') return false;
  const before = tokens[k - 1];
  const after = tokens[k + 1];
  if (after?.value === '=') return false;
  if (before?.kind === 'symbol' && before.value === '.') return false;
  if (before?.kind === 'symbol' && before.value === ':') {
    return !(after && (after.value === '(' || after.value === '{' || after.kind === 'string'));
  }
  return true;
}

export interface CallContext {
  /** The function called: `Vehicle.Create`, `task:Send`. */
  callee: string;
  /** The `(` token's index. */
  open: number;
  /** Which argument the position is in, from 0. */
  argument: number;
  /** The first token of each argument so far (index), up to the position's. */
  argumentStarts: number[];
}

const OPEN = new Set(['(', '{', '[']);
const CLOSE = new Set([')', '}', ']']);

/** The call whose argument list holds `offset`, if any (the innermost one). */
export function callAt(tokens: Token[], offset: number): CallContext | undefined {
  // The last token that starts before the offset.
  let i = tokens.length - 1;
  while (i >= 0 && tokens[i]!.start >= offset) i--;
  let depth = 0;
  for (; i >= 0; i--) {
    const t = tokens[i]!;
    if (t.kind !== 'symbol') continue;
    if (CLOSE.has(t.value)) {
      // A closed group the offset is after.
      if (t.end <= offset) depth++;
      continue;
    }
    if (OPEN.has(t.value)) {
      if (depth > 0) {
        depth--;
        continue;
      }
      if (t.value !== '(') return undefined;
      const callee = calleeBefore(tokens, i);
      if (!callee) return undefined;
      const argumentStarts: number[] = [];
      let d = 0;
      let argument = 0;
      if (i + 1 < tokens.length && tokens[i + 1]!.start < offset) argumentStarts.push(i + 1);
      for (let k = i + 1; k < tokens.length && tokens[k]!.start < offset; k++) {
        const u = tokens[k]!;
        if (u.kind !== 'symbol') continue;
        if (OPEN.has(u.value)) d++;
        else if (CLOSE.has(u.value)) d--;
        else if (u.value === ',' && d === 0) {
          argument++;
          if (k + 1 < tokens.length && tokens[k + 1]!.start < offset) argumentStarts.push(k + 1);
        }
      }
      return { callee, open: i, argument, argumentStarts };
    }
  }
  return undefined;
}

/** The dotted name just before a `(`: `Vehicle.Create`, `task:Send`. */
function calleeBefore(tokens: Token[], open: number): string | undefined {
  let k = open - 1;
  const name = tokens[k];
  if (!name || name.kind !== 'name') return undefined;
  let callee = name.value;
  k--;
  while (k >= 1) {
    const sep = tokens[k]!;
    const prev = tokens[k - 1]!;
    if (sep.kind === 'symbol' && (sep.value === '.' || sep.value === ':') && prev.kind === 'name') {
      callee = prev.value + sep.value + callee;
      k -= 2;
    } else {
      break;
    }
  }
  return callee;
}

/** Whether the offset is inside one of the ranges. */
export function within(ranges: Range[], offset: number): boolean {
  return ranges.some((r) => offset >= r.start && offset <= r.end);
}
