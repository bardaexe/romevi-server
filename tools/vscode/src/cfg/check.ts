// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// What the server would say about a server.cfg line (crates/romevi-server/src/config.rs and
// config/values.rs), from the commands and settings of romevi-api.json.
import { ApiCommand, ApiSetting, CommandParam, Reference } from '../api';
import { Finding } from '../findings';
import { checkResourceName, isCategory, near } from '../rules';
import { CfgLine, Word } from './parse';

/** The resources a server's `resources` folder has, and its `[category]` folders. */
export interface ResourceIndex {
  /** Resource names, each with the folders (relative to `resources`) that hold one by that name. */
  resources: Map<string, string[]>;
  categories: Set<string>;
}

export interface CfgContext {
  /** The server's resources, when its `resources` folder was found. */
  resources?: ResourceIndex;
  /** Whether a file exists, relative to the folder of server.cfg (for `exec`). */
  exists?: (relative: string) => boolean;
}

/** A setting's range: its own, or the one its description gives ("a number from 1 to 100"). */
export function settingRange(setting: ApiSetting): { min: number; max: number; unit: string | null } | undefined {
  if (setting.range) return setting.range;
  const m = /from (-?[0-9.]+) to (-?[0-9.]+)(?: ([a-z]+))?/.exec(setting.takes);
  return m ? { min: Number(m[1]), max: Number(m[2]), unit: m[3] ?? null } : undefined;
}

/** The words a text setting takes, when its description lists them (`error`, `warn` or `trace`). */
export function settingChoices(setting: ApiSetting): string[] {
  if (setting.type === 'switch') return ['on', 'off'];
  if (!/^(`[^`]+`)(, `[^`]+`)*,? or `[^`]+`$/.test(setting.takes.trim())) return [];
  return [...setting.takes.matchAll(/`([^`]+)`/g)].map((m) => m[1]!);
}

/** A command parameter's range, from its words ("2 to 128."). */
export function paramRange(param: CommandParam): { min: number; max: number } | undefined {
  if (param.type !== 'integer' && param.type !== 'number') return undefined;
  const m = /(-?[0-9.]+) to (-?[0-9.]+)/.exec(param.doc);
  return m ? { min: Number(m[1]), max: Number(m[2]) } : undefined;
}

const SWITCH = ['on', 'off', '1', '0', 'true', 'false', 'yes', 'no'];

function isEndpoint(value: string): boolean {
  const v4 = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3}):(\d{1,5})$/.exec(value);
  if (v4) return v4.slice(1, 5).every((p) => Number(p) <= 255) && Number(v4[5]) <= 65535;
  const v6 = /^\[([0-9a-fA-F:.]+)\]:(\d{1,5})$/.exec(value);
  return !!v6 && Number(v6[2]) <= 65535;
}

/** How many arguments a command takes in server.cfg. */
function arity(command: ApiCommand): [number, number] {
  // `set` in server.cfg needs both its name and its value (config.rs).
  if (command.name === 'set') return [2, 2];
  const required = command.params.filter((p) => !p.optional).length;
  const variadic = command.params.some((p) => p.name.endsWith('...') || p.type === 'text');
  return [required, variadic ? Infinity : command.params.length];
}

export function checkCfg(lines: CfgLine[], ref: Reference, context: CfgContext): Finding[] {
  const findings: Finding[] = [];
  const add = (at: { start: number; end: number }, severity: Finding['severity'], code: string, message: string, unnecessary = false) =>
    findings.push({ start: at.start, end: at.end, severity, code, message, unnecessary });
  const seen = new Map<string, Word>();

  for (const line of lines) {
    if (line.error) {
      add(line.error, 'error', 'syntax', line.error.message);
      continue;
    }
    const [head, ...args] = line.words;
    if (!head) continue;
    const command = ref.cfgCommands.get(head.value);
    if (!command) {
      const other = ref.commands.get(head.value);
      if (other) {
        add(head, 'error', 'not-a-cfg-line', `\`${head.value}\` is a console command, not a server.cfg line: type it on the server's console`);
      } else {
        const guess = near(head.value, ref.cfgCommands.keys());
        add(head, 'error', 'unknown-command', `unsupported directive \`${head.value}\`${guess ? ` (did you mean \`${guess}\`?)` : ''}; see server.cfg.example`);
      }
      continue;
    }
    if (command.status === 'ignored') {
      add({ start: line.words[0]!.start, end: line.words[line.words.length - 1]!.end }, 'warning', 'ignored-command', command.summary, true);
      continue;
    }
    const [min, max] = arity(command);
    if (args.length < min || args.length > max) {
      const at = args.length > max ? { start: args[max]!.start, end: args[args.length - 1]!.end } : head;
      add(at, 'error', 'arguments', `\`${command.name}\` takes ${describeArity(min, max)}: ${command.usage}`);
      continue;
    }
    if (command.name === 'endpoint_add_tcp' || command.name === 'endpoint_add_udp') {
      const previous = seen.get(command.name);
      if (previous) add(head, 'error', 'duplicate-endpoint', `one ${command.name} line at most (the server listens on one address)`);
      seen.set(command.name, head);
    }
    if (command.name === 'endpoint_add_tcp') {
      // The server listens on UDP only: the old line still starts it, read as the UDP address.
      add(head, 'warning', 'renamed-command', 'endpoint_add_tcp is now endpoint_add_udp: the server listens on this address over UDP; rename the line and open the UDP port');
    }
    switch (command.name) {
      case 'set':
        checkSet(args[0]!, args[1]!, ref, add);
        continue;
      case 'ensure':
      case 'start':
        checkStart(command.name, args[0]!, context, add);
        continue;
      case 'exec':
        if (context.exists && !context.exists(args[0]!.value)) {
          add(args[0]!, 'warning', 'missing-file', `\`${args[0]!.value}\` does not exist beside server.cfg`);
        }
        continue;
      case 'sv_hostname': {
        const v = args[0]!;
        if (v.value === '' || [...v.value].length > 64 || /[\x00-\x1f\x7f]/.test(v.value)) {
          add(v, 'error', 'value', 'invalid server name: 1 to 64 characters on one line');
        }
        continue;
      }
      case 'endpoint_add_tcp':
      case 'endpoint_add_udp':
        if (!isEndpoint(args[0]!.value)) {
          add(args[0]!, 'error', 'value', 'invalid endpoint address: `ip:port`, such as `0.0.0.0:46060`');
        }
        continue;
    }
    command.params.forEach((param, i) => {
      const word = args[i];
      if (word) checkParam(command, param, word, add);
    });
  }
  return findings;
}

function describeArity(min: number, max: number): string {
  const n = (k: number) => (k === 1 ? 'one argument' : `${k} arguments`);
  if (min === max) return n(min);
  if (max === Infinity) return `at least ${n(min)}`;
  return `${min} to ${max} arguments`;
}

type Add = (at: { start: number; end: number }, severity: Finding['severity'], code: string, message: string, unnecessary?: boolean) => void;

function checkParam(command: ApiCommand, param: CommandParam, word: Word, add: Add): void {
  if (param.choices.length && !param.choices.includes(word.value)) {
    add(word, 'error', 'value', `\`${command.name}\` takes ${param.choices.map((c) => `\`${c}\``).join(' or ')} as its ${param.name}, not \`${word.value}\``);
    return;
  }
  const length = /up to ([0-9]+) characters/i.exec(param.doc);
  if (param.type === 'string' && length && ([...word.value].length > Number(length[1]) || word.value.trim() === '')) {
    add(word, 'error', 'value', `${command.name} takes one word of up to ${length[1]} characters`);
    return;
  }
  if (param.type === 'string' && /no spaces/i.test(param.doc) && /[\s\x00-\x1f\x7f]/.test(word.value.trim())) {
    add(word, 'error', 'value', `${command.name} takes one word, without spaces`);
    return;
  }
  const range = paramRange(param);
  if (param.type === 'integer') {
    const n = /^-?[0-9]+$/.test(word.value) ? Number(word.value) : NaN;
    if (Number.isNaN(n)) {
      add(word, 'error', 'value', `\`${command.name}\` takes a whole number as its ${param.name}, not \`${word.value}\``);
    } else if (range && (n < range.min || n > range.max)) {
      add(word, 'error', 'range', `${command.name} must be ${range.min} to ${range.max}`);
    }
  }
}

function checkSet(key: Word, value: Word, ref: Reference, add: Add): void {
  const setting = ref.settings.get(key.value);
  if (!setting) {
    // A variable for resources (`Server.GetSetting`).
    if (key.value.length < 1 || key.value.length > 64 || !/^[A-Za-z0-9_\-.:]+$/.test(key.value)) {
      add(key, 'error', 'variable-name', "a variable's name is up to 64 letters, digits, _ - . or :");
    } else {
      const guess = near(key.value, [...ref.settings.values()].filter((s) => s.status === 'active').map((s) => s.name));
      if (guess && guess !== key.value) {
        add(key, 'information', 'variable', `\`${key.value}\` is not one of the server's settings, so it is a variable for resources (\`Server.GetSetting\`). Did you mean \`${guess}\`?`);
      }
    }
    if (value.value.length > 1024 || /[\x00-\x1f\x7f]/.test(value.value)) {
      add(value, 'error', 'value', "a variable's value is up to 1024 characters on one line");
    }
    return;
  }
  if (setting.status === 'refused') {
    add(key, 'error', 'refused-setting', `${setting.name} is no longer a server.cfg setting; see server.cfg.example`);
    return;
  }
  if (setting.status === 'ignored') {
    add({ start: key.start, end: value.end }, 'warning', 'ignored-setting', setting.summary, true);
    return;
  }
  const v = value.value.trim();
  const range = settingRange(setting);
  const unit = range?.unit ? ` ${range.unit}` : '';
  switch (setting.type) {
    case 'number': {
      const n = /^-?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?$/.test(v) ? Number(v) : NaN;
      if (Number.isNaN(n) || (range && (n < range.min || n > range.max))) {
        add(value, 'error', 'range', range ? `${setting.name} must be ${range.min} to ${range.max}${unit}` : `${setting.name} must be a number`);
      }
      return;
    }
    case 'whole': {
      const n = /^[0-9]+$/.test(v) ? Number(v) : NaN;
      if (Number.isNaN(n) || (range && (n < range.min || n > range.max))) {
        add(value, 'error', 'range', range ? `${setting.name} must be a whole number, ${range.min} to ${range.max}${unit}` : `${setting.name} must be a whole number`);
      }
      return;
    }
    case 'switch':
      if (!SWITCH.includes(v.toLowerCase())) add(value, 'error', 'value', `${setting.name} must be on or off`);
      return;
    case 'text': {
      const choices = settingChoices(setting);
      if (choices.length && !choices.includes(v)) {
        add(value, 'error', 'value', `${setting.name} must be one of ${choices.map((c) => `\`${c}\``).join(', ')}, not \`${v}\``);
        return;
      }
      if (range) {
        const n = Number(v);
        if (v === '' || Number.isNaN(n) || n < range.min || n > range.max) {
          add(value, 'error', 'range', `${setting.name} must be ${range.min} to ${range.max}${unit}`);
        }
        return;
      }
      if (setting.name === 'license_key' && v !== '' && (!v.startsWith('romevi_sk_') || v.length > 96)) {
        add(value, 'error', 'value', 'license_key must be the key from the portal (romevi_sk_...)');
      }
      if (setting.takes.includes('ip:port') && !isEndpoint(v)) {
        add(value, 'error', 'value', `${setting.name} takes \`ip:port\``);
      }
      if (/folder under server\.cfg's folder/.test(setting.takes) && (v === '' || /^([\\/]|[A-Za-z]:)/.test(v) || v.split(/[\\/]/).includes('..'))) {
        add(value, 'error', 'value', `${setting.name} takes ${setting.takes}`);
      }
      if (/whole number/.test(setting.takes) && !/^[0-9]+$/.test(v)) {
        add(value, 'error', 'value', `${setting.name} takes ${setting.takes}`);
      }
    }
  }
}

function checkStart(command: string, word: Word, context: CfgContext, add: Add): void {
  const name = word.value;
  if (isCategory(name)) {
    if (context.resources && !context.resources.categories.has(name)) {
      add(word, 'error', 'unknown-category', `there is no category folder called \`${name}\` in resources (categories are folders whose name is in brackets, such as resources/[core])`);
    }
    return;
  }
  const why = checkResourceName(name);
  if (why) {
    add(word, 'error', 'name', `${command} takes one resource name (its folder's name) or a [category]: ${why}`);
    return;
  }
  if (!context.resources) return;
  const folders = context.resources.resources.get(name);
  if (!folders) {
    const guess = near(name, context.resources.resources.keys());
    add(word, 'warning', 'unknown-resource', `there is no resource called \`${name}\` in resources${guess ? ` (did you mean \`${guess}\`?)` : ''}`);
  } else if (folders.length > 1) {
    add(word, 'error', 'duplicate-resource', `the name \`${name}\` is taken by ${folders.length} folders (${folders.join(' and ')}); neither can load until one is renamed`);
  }
}
