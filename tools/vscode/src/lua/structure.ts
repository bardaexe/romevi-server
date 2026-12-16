// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// What the editor needs to know about a Lua file's shape: where in-game function bodies are,
// and which call (and which argument of it) a position is in.
import { Token } from './tokens';

export interface Range {
  start: number;
  end: number;
}

/**
 * The bodies of `InGameFunction(function(...) <body> end)`: from just after the parameter
 * list to the `end` that closes the function (or the end of the text while it is typed).
 */
export function inGameBodies(tokens: Token[], textLength: number): Range[] {
  const bodies: Range[] = [];
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]!;
    if (t.kind !== 'name' || t.value !== 'InGameFunction') continue;
    const before = tokens[i - 1];
    if (before && before.kind === 'symbol' && (before.value === '.' || before.value === ':')) continue;
    if (tokens[i + 1]?.value !== '(' || tokens[i + 2]?.value !== 'function') continue;
    let j = i + 3;
    if (tokens[j]?.kind === 'name') j++;
    if (tokens[j]?.value !== '(') continue;
    // The parameter list.
    while (j < tokens.length && tokens[j]!.value !== ')') j++;
    const paramsEnd = tokens[j];
    if (!paramsEnd) continue;
    const end = blockEnd(tokens, j + 1);
    bodies.push({ start: paramsEnd.end, end: end === undefined ? textLength : tokens[end]!.start });
  }
  return bodies;
}

/** The index of the `end` (or `until`) that closes a block opened just before `from`. */
export function blockEnd(tokens: Token[], from: number): number | undefined {
  let depth = 1;
  for (let k = from; k < tokens.length; k++) {
    const t = tokens[k]!;
    if (t.kind !== 'keyword') continue;
    switch (t.value) {
      case 'function':
      case 'do':
      case 'if':
      case 'repeat':
        depth++;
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
