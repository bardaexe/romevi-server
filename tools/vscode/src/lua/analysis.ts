// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// A script's tokens, its in-game function bodies, and which side each position runs on; and
// the problems the extension reports on its own (LuaLS reports the rest).
import { Reference, Side } from '../api';
import { Finding } from '../findings';
import { ScriptKind } from '../manifest/parse';
import { Range, inGameBodies } from './structure';
import { Token, keywordOf, tokenAt, tokenize } from './tokens';

export class LuaAnalysis {
  readonly tokens: Token[];
  readonly bodies: Range[];

  /**
   * `compatible`: the resource's `compatible_mode 'on'`, in which Pluto's keywords are plain
   * names. A manifest is always read so.
   */
  constructor(readonly text: string, readonly kind: ScriptKind, compatible = false) {
    this.tokens = tokenize(text, { compatible: compatible || kind === 'manifest' });
    this.bodies = kind === 'manifest' ? [] : inGameBodies(this.tokens, text.length);
  }

  /** Where code at `offset` runs. */
  sideAt(offset: number): Side {
    return this.bodies.some((b) => offset >= b.start && offset <= b.end) ? 'ingame' : 'server';
  }

  tokenAt(offset: number): Token | undefined {
    return tokenAt(this.tokens, offset);
  }
}

/** Names declared in the file (locals, parameters, loop variables, local functions, classes). */
function declaredNames(tokens: Token[]): Set<string> {
  const names = new Set<string>();
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]!;
    // A lambda's parameters: `|a, b| -> ...`.
    if (t.kind === 'symbol' && t.value === '|' && lambdaParams(tokens, i, names)) continue;
    if (t.kind !== 'keyword') continue;
    const word = keywordOf(t.value);
    if (word === 'class' || word === 'enum') {
      // `class Name`, `enum Name`, `enum class Name`.
      let j = i + 1;
      if (keywordOf(tokens[j]?.value ?? '') === 'class') j++;
      if (tokens[j]?.kind === 'name') names.add(tokens[j]!.value);
      continue;
    }
    if (t.value === 'local' || t.value === 'for') {
      let j = i + 1;
      if (tokens[j]?.value === 'function') j++;
      while (tokens[j]?.kind === 'name') {
        names.add(tokens[j]!.value);
        j++;
        if (tokens[j]?.value === '<') j += 3; // <const>, <close>
        if (tokens[j]?.value !== ',') break;
        j++;
      }
    } else if (t.value === 'function') {
      let j = i + 1;
      // `function Name(...)`: the file's own global.
      if (tokens[j]?.kind === 'name') names.add(tokens[j]!.value);
      while (tokens[j] && tokens[j]!.value !== '(') j++;
      for (j++; tokens[j] && tokens[j]!.value !== ')'; j++) if (tokens[j]!.kind === 'name') names.add(tokens[j]!.value);
    }
  }
  // `Name = value` at the start of a statement: a global the file sets.
  for (let i = 0; i < tokens.length - 1; i++) {
    const t = tokens[i]!;
    const prev = tokens[i - 1];
    if (t.kind === 'name' && tokens[i + 1]!.value === '=' && !(prev && prev.kind === 'symbol' && ['.', ':', ',', '{', ';'].includes(prev.value))) {
      names.add(t.value);
    }
  }
  return names;
}

/** Adds the parameters of the lambda whose `|` is at `at`; false when it is not one. */
function lambdaParams(tokens: Token[], at: number, names: Set<string>): boolean {
  const found: string[] = [];
  let j = at + 1;
  for (; j < tokens.length && tokens[j]!.value !== '|'; j++) {
    const u = tokens[j]!;
    if (u.kind === 'name') found.push(u.value);
    else if (!(u.kind === 'symbol' && [',', ':', '?', '='].includes(u.value)) && u.kind !== 'number' && u.kind !== 'string') return false;
  }
  if (tokens[j + 1]?.value !== '->') return false;
  for (const name of found) names.add(name);
  return true;
}

/** What a global name is on a side: one it has, a server-only one, a native, or unknown. */
function globalFindings(analysis: LuaAnalysis, ref: Reference): Finding[] {
  const findings: Finding[] = [];
  const declared = declaredNames(analysis.tokens);
  const { tokens } = analysis;
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]!;
    if (t.kind !== 'name' || declared.has(t.value)) continue;
    const prev = tokens[i - 1];
    if (prev && prev.kind === 'symbol' && (prev.value === '.' || prev.value === ':' || prev.value === '::' || prev.value === 'goto')) continue;
    const next = tokens[i + 1];
    // A table's key: `{ name = 1 }`.
    if (next?.value === '=' && prev && (prev.value === '{' || prev.value === ',' || prev.value === ';')) continue;
    const side = analysis.sideAt(t.start);
    if (ref.globals[side].has(t.value)) continue;
    const native = next?.value === '(' && t.value.length > 3 ? ref.native(t.value) : undefined;
    if (native) {
      findings.push({
        start: t.start,
        end: t.end,
        severity: 'information',
        code: 'bare-native',
        message:
          side === 'ingame'
            ? `${native.name} is a native: call it as \`Native.${native.domain}.${native.name}(...)\`.`
            : `${native.name} is a native: it runs in a player's game. From the server, \`player.Native.${native.domain}.${native.name}(...)\` (or \`player.Native.Await.${native.domain}.${native.name}(...)\` for its answer); or call it inside an in-game function.`,
      });
      continue;
    }
    if (side !== 'ingame') continue;
    const server = ref.globals.server.get(t.value);
    if (server && !server.sides.includes(side)) {
      findings.push({
        start: t.start,
        end: t.end,
        severity: 'warning',
        code: 'server-global-in-game',
        message: `\`${t.value}\` is a server script's; an in-game function runs in the player's game and does not have it. Report to the server (\`Server.Report(data)\`) and do it there.`,
      });
    }
  }
  return findings;
}

export function checkLua(analysis: LuaAnalysis, ref: Reference): Finding[] {
  if (analysis.kind === 'manifest') return [];
  return globalFindings(analysis, ref);
}
