// A script's tokens, its in-game function bodies, and which side each position runs on; and
// the problems the extension reports on its own (LuaLS reports the rest).
import { Native, Reference, Side } from '../api';
import { Finding } from '../findings';
import { ScriptKind } from '../manifest/parse';
import { CallContext, Range, callAt, inGameBodies } from './structure';
import { Token, tokenAt, tokenize } from './tokens';

export class LuaAnalysis {
  readonly tokens: Token[];
  readonly bodies: Range[];

  constructor(readonly text: string, readonly kind: ScriptKind) {
    this.tokens = tokenize(text);
    this.bodies = kind === 'legacy' || kind === 'manifest' ? [] : inGameBodies(this.tokens, text.length);
  }

  /** Where code at `offset` runs. */
  sideAt(offset: number): Side {
    if (this.kind === 'legacy') return 'legacy';
    return this.bodies.some((b) => offset >= b.start && offset <= b.end) ? 'ingame' : 'server';
  }

  tokenAt(offset: number): Token | undefined {
    return tokenAt(this.tokens, offset);
  }

  callAt(offset: number): CallContext | undefined {
    return callAt(this.tokens, offset);
  }

  /** The string that names a native at `offset`, with its call, if the offset is in one. */
  nativeStringAt(offset: number): { token: Token; call: CallContext } | undefined {
    const token = this.tokenAt(offset);
    if (!token || token.kind !== 'string') return undefined;
    if (offset < token.contentStart! || offset > token.contentEnd!) return undefined;
    const call = this.callAt(token.start + 1);
    if (!call) return undefined;
    const index = nativeArgument(call.callee);
    if (index === undefined || call.argument !== index) return undefined;
    // The string must be the whole argument, not part of an expression.
    if (this.tokens[call.argumentStarts[index]!] !== token) return undefined;
    return { token, call };
  }

  /** For a native call (`InvokeNative(player, 'NAME', ...)`), the native's name and the argument at `offset`. */
  nativeCallAt(offset: number): { name: string; nameToken: Token; argument: number; call: CallContext } | undefined {
    const call = this.callAt(offset);
    if (!call) return undefined;
    const index = nativeArgument(call.callee);
    if (index === undefined || call.argument <= index) return undefined;
    const nameToken = this.tokens[call.argumentStarts[index]!];
    if (!nameToken || nameToken.kind !== 'string') return undefined;
    return { name: nameToken.value, nameToken, argument: call.argument - index - 1, call };
  }
}

/** Which argument of a call names a native: `InvokeNative(player, NAME, ...)`, `Citizen.InvokeNative(NAME, ...)`. */
export function nativeArgument(callee: string): number | undefined {
  switch (callee) {
    case 'InvokeNative':
    case 'AwaitNative':
      return 1;
    case 'Citizen.InvokeNative':
      return 0;
    default:
      return undefined;
  }
}

/** Names declared in the file (locals, parameters, loop variables, local functions). */
function declaredNames(tokens: Token[]): Set<string> {
  const names = new Set<string>();
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]!;
    if (t.kind !== 'keyword') continue;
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
    if (side === 'server') {
      if (next?.value !== '(' || ref.globals.server.has(t.value)) continue;
      const native = ref.native(t.value);
      if (native && t.value.length > 3) {
        findings.push({
          start: t.start,
          end: t.end,
          severity: 'information',
          code: 'native-on-server',
          message: `${native.name} is a native: it runs in a player's game. From a server script, \`InvokeNative(player, '${t.value}', ...)\` or \`AwaitNative(player, '${t.value}', ...)\`; or call it inside an in-game function.`,
        });
      }
      continue;
    }
    if (ref.globals[side].has(t.value) || ref.native(t.value)) continue;
    const server = ref.globals.server.get(t.value);
    if (server && !server.sides.includes(side)) {
      findings.push({
        start: t.start,
        end: t.end,
        severity: 'warning',
        code: side === 'ingame' ? 'server-global-in-game' : 'server-global-in-legacy',
        message:
          side === 'ingame'
            ? `\`${t.value}\` is a server script's; an in-game function runs in the player's game and does not have it. Report to the server (\`Report(data)\`) and do it there.`
            : `\`${t.value}\` is a server script's; a legacy client script runs in the player's game and does not have it.`,
      });
    }
  }
  return findings;
}

/** Native names in `InvokeNative`/`AwaitNative` that the natives table does not have, or that never run. */
function nativeNameFindings(analysis: LuaAnalysis, ref: Reference): Finding[] {
  const findings: Finding[] = [];
  for (const t of analysis.tokens) {
    if (t.kind !== 'string' || !t.closed) continue;
    const found = analysis.nativeStringAt(t.contentStart!);
    if (!found) continue;
    const native: Native | undefined = ref.native(t.value);
    const at = { start: t.contentStart!, end: t.contentEnd! };
    if (!native) {
      if (/^0x[0-9a-f]+$/i.test(t.value)) continue;
      findings.push({ ...at, severity: 'warning', code: 'unknown-native', message: `\`${t.value}\` is not a native of game build ${ref.api.game_build}: the call fails` });
    } else if (native.refused) {
      findings.push({
        ...at,
        severity: 'warning',
        code: 'refused-native',
        message: native.refused === 'crash' ? `${native.name} never runs: it crashes the game, so the server refuses it` : `${native.name} never runs: it has no name yet`,
      });
    }
  }
  return findings;
}

export function checkLua(analysis: LuaAnalysis, ref: Reference): Finding[] {
  if (analysis.kind === 'manifest') return [];
  return [...globalFindings(analysis, ref), ...nativeNameFindings(analysis, ref)];
}
