// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// docs/api/romevi-api.json, as the extension reads it. The schema is
// docs/api/romevi-api.schema.json; only the fields the extension uses are typed here.

export type Side = 'server' | 'ingame';

export interface Param {
  name: string;
  type: string;
  optional: boolean;
  variadic: boolean;
  doc: string;
}

export interface Example {
  title: string;
  lua: string;
}

/**
 * A name scripts use, as the extension shows it: a class or group (`Player`), one of its
 * functions or hooks (`Player.Get`), a method (`Player:Spawn`) or a Lua global ROME VI defines
 * (`print`). Built from the classes and globals of the reference.
 */
export interface ApiFunction {
  id: string;
  name: string;
  kind: 'function' | 'method' | 'table' | 'callable' | 'variable';
  sides: Side[];
  summary: string;
  description: string;
  params: Param[];
  returns: { type: string; name?: string; doc: string }[];
  overloads: string[];
  type: string | null;
  since: string | null;
  see: string[];
  examples: Example[];
  defined_in: string;
}

export interface CommandParam {
  name: string;
  type: string;
  optional: boolean;
  choices: string[];
  doc: string;
}

export type Context = 'server.cfg' | 'console' | 'resource' | 'player';

export interface ApiCommand {
  id: string;
  name: string;
  aliases: string[];
  contexts: Context[];
  group: string | null;
  summary: string;
  description: string;
  usage: string;
  params: CommandParam[];
  options: { name: string; value: string | null; doc: string }[];
  ace: string | null;
  status: 'active' | 'ignored' | 'refused';
  default: string | null;
  live: boolean;
  console: string | null;
  example: string | null;
  see: string[];
  defined_in: string;
}

export interface ApiSetting {
  id: string;
  name: string;
  summary: string;
  description: string;
  type: 'number' | 'whole' | 'switch' | 'text';
  takes: string;
  range: { min: number; max: number; unit: string | null } | null;
  default: string | null;
  live: boolean;
  console: string | null;
  convar: boolean;
  status: 'active' | 'ignored' | 'refused';
  example: string;
  see: string[];
  defined_in: string;
}

export interface ManifestKey {
  id: string;
  name: string;
  aliases: string[];
  status: 'read';
  summary: string;
  description: string;
  takes: string;
  example: string | null;
  see: string[];
  defined_in: string;
}

export interface ApiAce {
  id: string;
  object: string;
  summary: string;
  allowed_by_default: string[];
  command: string | null;
}

export interface ApiPrincipal {
  id: string;
  name: string;
  summary: string;
}

export interface ApiEvent {
  id: string;
  name: string;
  audience: 'resources' | 'game' | 'internal';
  summary: string;
  description: string;
  source: string;
  args: Param[];
  fields: { name: string; type: string; optional: boolean; doc: string }[];
  since: string | null;
  see: string[];
}

export interface Native {
  id: string;
  name: string;
  namespace: string;
  /** `Native.<domain>.<name>`. */
  domain: string;
  hash: string;
  params: { name: string; type: string }[];
  returns: string;
  confidence: string;
  aliases: string[];
  refused: 'crash' | 'unnamed' | null;
  fully_documented: boolean;
  docs_page: string;
  examples: Example[];
}

/** A function, a method, or the call of a class (schema 2). */
export interface ApiMember {
  id: string;
  name: string;
  sides: ('server' | 'ingame')[];
  summary: string;
  description: string;
  params: Param[];
  returns: { type: string; name?: string; doc: string }[];
  reasons: string[];
  waits: boolean;
  since: string | null;
  see: string[];
  examples: Example[];
  defined_in: string;
}

/** A class, a group or a value type of the API, with its members (schema 2). */
export interface ApiClass {
  id: string;
  name: string;
  kind: 'class' | 'group' | 'value';
  sides: ('server' | 'ingame')[];
  extends: string | null;
  global: boolean;
  summary: string;
  description: string;
  call: ApiMember | null;
  properties: { id: string; name: string; type: string; sides: ('server' | 'ingame')[]; summary: string }[];
  functions: ApiMember[];
  methods: ApiMember[];
  hooks: {
    id: string;
    name: string;
    sides: ('server' | 'ingame')[];
    params: Param[];
    args: Param[];
    asks: boolean;
    summary: string;
    description: string;
    see: string[];
    examples: Example[];
    defined_in: string;
  }[];
  see: string[];
  examples: Example[];
  defined_in: string;
}

/** One of Lua's own names whose behaviour ROME VI defines (`print`, `require`). */
export interface ApiGlobal {
  id: string;
  name: string;
  sides: ('server' | 'ingame')[];
  summary: string;
  description: string;
  params: Param[];
  returns: { type: string; name?: string; doc: string }[];
  since: string | null;
  see: string[];
  examples: Example[];
  defined_in: string;
}

export interface Api {
  schema_version: number;
  generated_by: string;
  protocol: string;
  game_build: string;
  counts: Record<string, number>;
  /** The API's classes and groups. */
  classes: ApiClass[];
  /** Lua's own names whose behaviour ROME VI defines. */
  globals: ApiGlobal[];
  events: ApiEvent[];
  commands: ApiCommand[];
  settings: ApiSetting[];
  convars: { id: string; name: string; summary: string; type: string; default: string | null; setting: string }[];
  manifest: ManifestKey[];
  aces: ApiAce[];
  principals: ApiPrincipal[];
  natives: {
    source: string;
    count: number;
    callable: number;
    fully_documented_rule: string;
    fully_documented: number;
    refused_names: { name: string; is: string }[];
    entries: Native[];
  };
}

/** The schema version this extension reads. */
export const SCHEMA_VERSION = 2;

/** The reference with lookups the extension needs, built once. */
export class Reference {
  readonly manifestKeys = new Map<string, ManifestKey>();
  readonly cfgCommands = new Map<string, ApiCommand>();
  readonly commands = new Map<string, ApiCommand>();
  readonly settings = new Map<string, ApiSetting>();
  /** Natives by every name they answer to: name and aliases. */
  readonly natives = new Map<string, Native>();
  /** The global names scripts have, by side: classes, groups and Lua globals ROME VI defines. */
  readonly globals: Record<Side, Map<string, ApiFunction>> = {
    server: new Map(),
    ingame: new Map(),
  };
  /** Every name of the API, members included (`Player.Get`, `Player:Spawn`). */
  readonly entries: ApiFunction[] = [];
  readonly events = new Map<string, ApiEvent>();
  /** Every native once, in the order of the table. */
  readonly nativeList: Native[];

  constructor(readonly api: Api) {
    if (api.schema_version !== SCHEMA_VERSION) {
      throw new Error(
        `romevi-api.json has schema ${api.schema_version}; this extension reads schema ${SCHEMA_VERSION}`,
      );
    }
    for (const key of api.manifest) {
      this.manifestKeys.set(key.name, key);
      for (const alias of key.aliases) this.manifestKeys.set(alias, key);
    }
    for (const command of api.commands) {
      this.commands.set(command.name, command);
      // server.cfg takes a command by its own name only (the server's directive list).
      if (command.contexts.includes('server.cfg')) this.cfgCommands.set(command.name, command);
    }
    for (const command of api.commands) {
      for (const alias of command.aliases) {
        if (!this.commands.has(alias)) this.commands.set(alias, command);
      }
    }
    for (const setting of api.settings) this.settings.set(setting.name, setting);
    this.nativeList = api.natives.entries;
    for (const native of this.nativeList) {
      this.natives.set(native.name, native);
    }
    for (const native of this.nativeList) {
      for (const alias of native.aliases) if (!this.natives.has(alias)) this.natives.set(alias, native);
    }
    for (const entry of entriesOf(api)) {
      this.entries.push(entry);
      const global = entry.kind !== 'method' && !entry.name.includes('.');
      if (global) for (const side of entry.sides) if (!this.globals[side].has(entry.name)) this.globals[side].set(entry.name, entry);
    }
    for (const event of api.events) this.events.set(event.name, event);
  }

  /** A native by any of its names, or by its hash (`0x...`). */
  native(name: string): Native | undefined {
    const found = this.natives.get(name);
    if (found) return found;
    if (/^0x[0-9a-f]{1,16}$/i.test(name)) {
      const hash = '0x' + name.slice(2).toUpperCase().padStart(16, '0');
      return this.nativeList.find((n) => n.hash === hash);
    }
    return undefined;
  }
}

/** The classes (those scripts find by name), their members, and the Lua globals, as entries. */
function entriesOf(api: Api): ApiFunction[] {
  const entries: ApiFunction[] = [];
  const base = { overloads: [], type: null, since: null };
  for (const c of api.classes) {
    if (c.global) {
      entries.push({
        ...base,
        id: c.id,
        name: c.name,
        kind: c.call ? 'callable' : 'table',
        sides: c.sides,
        summary: c.summary,
        description: c.description,
        params: c.call?.params ?? [],
        returns: c.call?.returns ?? [],
        see: c.see,
        examples: c.examples,
        defined_in: c.defined_in,
      });
    }
    for (const m of c.functions) entries.push({ ...base, ...m, name: `${c.name}.${m.name}`, kind: 'function' });
    for (const m of c.methods) entries.push({ ...base, ...m, name: `${c.name}:${m.name}`, kind: 'method' });
    for (const h of c.hooks) {
      const handler = { name: 'fn', type: 'function', optional: false, variadic: false, doc: 'The handler.' };
      entries.push({
        ...base,
        ...h,
        name: `${c.name}.${h.name}`,
        kind: 'function',
        params: [...h.params, handler],
        returns: [{ type: 'Handler', doc: '' }],
      });
    }
  }
  for (const g of api.globals) entries.push({ ...base, ...g, kind: 'function' });
  return entries;
}

export function parseApi(text: string): Reference {
  return new Reference(JSON.parse(text) as Api);
}
