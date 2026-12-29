// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Calls of the API in a script, held against the reference: names it does not have, members of
// the other side, arguments that are left out, too many or of another kind. Only what the text
// alone proves is said: a value from a variable or another call is never judged.
import { ApiFunction, Param, Reference, Side } from '../api';
import { Finding } from '../findings';
import { near } from '../rules';
import type { LuaAnalysis } from './analysis';
import { blockEnd } from './structure';
import { Token } from './tokens';

const OPEN = new Set(['(', '{', '[']);
const CLOSE = new Set([')', '}', ']']);
const NATIVE = 'Native';
/** `player.Native.Await.<Domain>`: the same natives, waited for. */
const AWAIT = 'Await';
/** The value types: written as a call, they are no number, text or switch. */
const LITERALS = { string: 'text', number: 'a number', boolean: 'true or false', table: 'a table', function: 'a function', nil: 'nil' } as const;
type Literal = keyof typeof LITERALS;

/** The API's calls with a wrong name, side or argument. `declared`: names the file has itself. */
export function callFindings(analysis: LuaAnalysis, ref: Reference, declared: ReadonlySet<string>): Finding[] {
  const findings: Finding[] = [];
  const { tokens } = analysis;
  for (let i = 0; i < tokens.length; i++) {
    const owner = tokens[i]!;
    if (owner.kind !== 'name' || tokens[i + 1]?.value !== '.' || tokens[i + 2]?.kind !== 'name') continue;
    const isField = ['.', ':'].includes(tokens[i - 1]?.value ?? '');
    if (declared.has(owner.value) && !isField) continue;
    const side = analysis.sideAt(owner.start);
    if (owner.value === NATIVE) {
      const native = nativeFinding(tokens, i, isField, side, ref);
      if (native) findings.push(native);
    }
    if (isField || !ref.globals[side].has(owner.value)) continue;
    memberFindings(tokens, i, side, ref, findings);
  }
  return findings;
}

/** `Class.Member` at `at`, and its call when it is one. */
function memberFindings(tokens: Token[], at: number, side: Side, ref: Reference, findings: Finding[]): void {
  const owner = tokens[at]!.value;
  const member = tokens[at + 2]!;
  const next = tokens[at + 3];
  // `Player.Greeting = ...`, `function Player.greet()`: the script's own.
  if (next?.value === '=' || tokens[at - 1]?.value === 'function') return;
  const named = ref.membersOf(owner);
  const add = (severity: Finding['severity'], code: string, message: string, from = member, to = member) =>
    findings.push({ start: from.start, end: to.end, severity, code, message });
  const found = named.functions.get(member.value);
  if (!found) {
    // A native's domain has its own check, and methods and properties are not called this way.
    if (owner === NATIVE || named.others.has(member.value)) return;
    const guess = near(member.value, named.functions.keys());
    add('warning', 'unknown-member', `\`${owner}\` has no \`${member.value}\`.${guess ? ` Did you mean \`${owner}.${guess}\`?` : ''}`);
    return;
  }
  const here = found.filter((entry) => entry.sides.includes(side));
  if (!here.length) {
    add('warning', 'wrong-side', side === 'ingame'
      ? `\`${owner}.${member.value}\` is a server script's; this code runs in the player's game. Report to the server (\`Server.Report(data)\`) and do it there.`
      : `\`${owner}.${member.value}\` runs in a player's game only: call it inside an in-game function.`);
    return;
  }
  if (next?.value !== '(') return;
  const args = argumentsAt(tokens, at + 3);
  if (!args) return;
  const problems = here.map((entry) => argumentProblem(entry, args, tokens, ref));
  // One of the forms fits: fine.
  const problem = problems.every((p) => p !== undefined) ? problems[0] : undefined;
  if (problem) add('warning', problem.code, problem.message, problem.from ?? member, problem.to ?? member);
}

interface Argument {
  from: number;
  to: number;
}

/** The arguments of the call whose `(` is at `open`; undefined while it is unfinished. */
export function argumentsAt(tokens: Token[], open: number): Argument[] | undefined {
  const found: Argument[] = [];
  let depth = 0;
  let from = open + 1;
  for (let k = open + 1; k < tokens.length; k++) {
    const { kind, value } = tokens[k]!;
    if (kind === 'keyword' && value === 'function') {
      // A function's own commas are not the call's.
      const end = blockEnd(tokens, k + 1);
      if (end === undefined) return undefined;
      k = end;
    } else if (kind === 'keyword' && value !== 'nil' && value !== 'true' && value !== 'false' && !['and', 'or', 'not'].includes(value)) {
      // Another construct with blocks of its own: not judged.
      return undefined;
    } else if (kind !== 'symbol') {
      continue;
    } else if (value === '|' || value === '->') {
      // A lambda's parameters have commas too.
      return undefined;
    } else if (OPEN.has(value)) {
      depth++;
    } else if (CLOSE.has(value)) {
      if (depth-- > 0) continue;
      if (value !== ')') return undefined;
      if (k > from || found.length) found.push({ from, to: k - 1 });
      return found.some((a) => a.to < a.from) ? undefined : found;
    } else if (value === ',' && depth === 0) {
      found.push({ from, to: k - 1 });
      from = k + 1;
    }
  }
  return undefined;
}

interface Problem {
  code: string;
  message: string;
  from?: Token;
  to?: Token;
}

/** What is wrong with a call's arguments, if the text shows it. */
function argumentProblem(entry: ApiFunction, args: Argument[], tokens: Token[], ref: Reference): Problem | undefined {
  const { params } = entry;
  const variadic = params.some((p) => p.variadic);
  if (args.length > params.length && !variadic) {
    const extra = args[params.length]!;
    const takes = params.length === 0 ? 'nothing' : params.length === 1 ? 'one argument' : `${params.length} arguments`;
    return { code: 'too-many-arguments', message: `\`${entry.name}\` takes ${takes}.`, from: tokens[extra.from], to: tokens[args.at(-1)!.to] };
  }
  const last = args.at(-1);
  // `f(...)` and `f(g())` may hand over any number.
  const open = last !== undefined && [')', '...'].includes(tokens[last.to]!.value);
  const missing = params.slice(args.length).find((p) => !p.optional && !p.variadic && !mayBeNil(p.type));
  if (missing && !open) {
    return { code: 'missing-argument', message: `\`${entry.name}\` needs \`${missing.name}\`: ${missing.doc || missing.type}` };
  }
  for (const [index, arg] of args.entries()) {
    const param = params[index];
    if (!param || param.variadic) return undefined;
    const wrong = kindProblem(entry, param, arg, tokens, ref);
    if (wrong) return wrong;
  }
  return undefined;
}

function kindProblem(entry: ApiFunction, param: Param, arg: Argument, tokens: Token[], ref: Reference): Problem | undefined {
  const literal = literalOf(tokens, arg);
  if (!literal || (literal.kind === 'nil' && param.optional)) return undefined;
  const takes = kindsOf(param.type, ref);
  if (!takes) return undefined;
  const words = takes.words;
  const fits = takes.kinds.has(literal.kind) || (literal.kind === 'string' && (literal.text === undefined || words.includes(literal.text)));
  if (fits) return undefined;
  const from = tokens[arg.from];
  const to = tokens[arg.to];
  if (literal.kind === 'string' && words.length) {
    const guess = near(literal.text ?? '', words);
    return { code: 'argument-value', from, to, message: `\`${param.name}\` of \`${entry.name}\` is ${words.map((w) => `'${w}'`).join(', ')}.${guess ? ` Did you mean '${guess}'?` : ''}` };
  }
  return { code: 'argument-kind', from, to, message: `\`${param.name}\` of \`${entry.name}\` takes \`${param.type}\`, not ${LITERALS[literal.kind]}.` };
}

/** What an argument is when it is written out: one literal, a table or a function, and nothing more. */
function literalOf(tokens: Token[], { from, to }: Argument): { kind: Literal; text?: string } | undefined {
  const first = tokens[from]!;
  if (from === to) {
    if (first.kind === 'string') return first.interpolated ? { kind: 'string' } : { kind: 'string', text: first.value };
    if (first.kind === 'number') return { kind: 'number' };
    if (first.value === 'true' || first.value === 'false') return { kind: 'boolean' };
    if (first.value === 'nil') return { kind: 'nil' };
    return undefined;
  }
  if (first.value === '-' && to === from + 1 && tokens[to]!.kind === 'number') return { kind: 'number' };
  if (first.value === 'function') return blockEnd(tokens, from + 1) === to ? { kind: 'function' } : undefined;
  if (first.value !== '{') return undefined;
  let depth = 0;
  for (let k = from; k <= to; k++) {
    if (tokens[k]!.kind !== 'symbol') continue;
    if (OPEN.has(tokens[k]!.value)) depth++;
    else if (CLOSE.has(tokens[k]!.value) && --depth === 0) return k === to ? { kind: 'table' } : undefined;
  }
  return undefined;
}

function mayBeNil(type: string): boolean {
  return type.endsWith('?') || type.split('|').some((part) => part === 'nil' || part === 'any');
}

/** The literals a type takes; undefined when it takes any, or is one this does not know. */
export function kindsOf(type: string, ref: Reference): { kinds: Set<Literal>; words: string[] } | undefined {
  const kinds = new Set<Literal>();
  const words: string[] = [];
  let text = type;
  if (text.endsWith('?')) {
    kinds.add('nil');
    text = text.slice(0, -1);
  }
  // `fun(...)` and `table<...>` have bars of their own.
  if (text.startsWith('fun(')) return { kinds: kinds.add('function'), words };
  if (text.startsWith('table<')) return text.endsWith('>') ? { kinds: kinds.add('table'), words } : undefined;
  if (text.startsWith('(')) return text.endsWith(')[]') ? { kinds: kinds.add('table'), words } : undefined;
  for (const part of text.split('|')) {
    const word = /^'([^']*)'$/.exec(part);
    if (word) words.push(word[1]!);
    else if (part === 'string' || part === 'number' || part === 'boolean' || part === 'table' || part === 'function' || part === 'nil') kinds.add(part);
    else if (part === 'integer') kinds.add('number');
    else if (part.endsWith('[]') || ref.shapes.has(part)) kinds.add('table');
    // An object of the API is none of the literals.
    else if (!ref.classes.has(part)) return undefined;
  }
  return { kinds, words };
}

/** `Native.<Domain>.<NAME>` in a game, `player.Native.[Await.]<Domain>.<NAME>` on the server. */
function nativeFinding(tokens: Token[], at: number, isField: boolean, side: Side, ref: Reference): Finding | undefined {
  let k = at + 2;
  if (isField && tokens[k]!.value === AWAIT && tokens[k + 1]?.value === '.') k += 2;
  const domain = tokens[k];
  if (domain?.kind !== 'name' || ref.membersOf(NATIVE).functions.has(domain.value)) return undefined;
  const finding = (token: Token, code: string, message: string): Finding => ({ start: token.start, end: token.end, severity: 'warning', code, message });
  const names = ref.domains.get(domain.value);
  if (!names) {
    // A field called Native of something else has no domain that is close to one.
    const guess = near(domain.value, ref.domains.keys());
    return isField && !guess ? undefined : finding(domain, 'unknown-domain', `Natives have no domain \`${domain.value}\`.${guess ? ` Did you mean \`${guess}\`?` : ''}`);
  }
  if (!isField && side === 'server') {
    return finding(tokens[at]!, 'wrong-side', `A native runs in one player's game: from the server, \`player.Native.${domain.value}\`, or call it inside an in-game function.`);
  }
  const name = tokens[k + 2];
  if (tokens[k + 1]?.value !== '.' || name?.kind !== 'name' || names.has(name.value)) return undefined;
  const known = ref.native(name.value);
  if (known) return finding(name, 'unknown-native', `Call it \`Native.${known.domain}.${known.name}\`.`);
  const guess = near(name.value, names);
  return finding(name, 'unknown-native', `The domain \`${domain.value}\` has no native \`${name.value}\`.${guess ? ` Did you mean \`${guess}\`?` : ''}`);
}
