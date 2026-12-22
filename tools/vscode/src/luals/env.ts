// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The LuaLS library this extension installs, made from the generated definition files
// (docs/api/lua). LuaLS's globals are the same for every file of a workspace, so only the
// server's globals stay globals; the in-game ones become fields of an environment table
// (`_INGAME`) that the LuaLS plugin (luals/plugin.lua) hands to in-game function bodies as their
// `_ENV`. The natives are classes only (`Native.<Domain>`, `player.Native.<Domain>`), shared by
// both.

/** The environment tables, by the definition file they are made from. */
export const ENVIRONMENTS = {
  ingame: { table: '_INGAME', class: 'romevi.env.ingame' },
  lua: { table: '_LUA', class: 'romevi.env.lua' },
} as const;

/** What an environment also has: Lua's own library, as ROME VI's scripts find it. */
const LUA_GLOBALS = [
  'assert', 'collectgarbage', 'error', 'getmetatable', 'ipairs', 'load', 'next', 'pairs', 'pcall',
  'rawequal', 'rawget', 'rawlen', 'rawset', 'require', 'select', 'setmetatable', 'tonumber',
  'tostring', 'type', 'xpcall', '_VERSION', 'coroutine', 'math', 'string', 'table', 'utf8', 'os',
  'print',
];

export interface LibraryOptions {
  /** The page of a native's documentation: `{name}` is replaced with its name. */
  nativeUrl: string;
}

export interface LibraryFile {
  name: string;
  text: string;
}

const IDENT = /^[A-Za-z_][A-Za-z0-9_]*/;

/**
 * Rewrites a definition file's globals as fields of `table`: `function X(` becomes
 * `function T.X(`, `X = {}` becomes `T.X = {}`, `A = B` becomes `T.A = T.B`. Classes
 * (`local X = {}` and their methods) stay as they are.
 */
export function toEnvironment(text: string, table: string, header: string): string {
  const lines = text.split(/\r?\n/);
  const locals = new Set<string>();
  for (const line of lines) {
    const m = /^local ([A-Za-z_][A-Za-z0-9_]*) = \{\}/.exec(line);
    if (m) locals.add(m[1]!);
  }
  const out: string[] = [];
  for (const line of lines) {
    if (line.startsWith('---@meta')) {
      out.push(`---@meta ${header}`);
      continue;
    }
    if (line === '' || line.startsWith('--') || line.startsWith('local ')) {
      out.push(line);
      continue;
    }
    if (line.startsWith('function ')) {
      const rest = line.slice('function '.length);
      const root = IDENT.exec(rest)?.[0];
      if (!root) {
        out.push(line);
        continue;
      }
      const after = rest.slice(root.length);
      // `function X(...)` is always a global; `function X.y` / `X:y` only when X is not a class.
      if (after.startsWith('(') || !locals.has(root)) {
        out.push(`function ${table}.${rest}`);
      } else {
        out.push(line);
      }
      continue;
    }
    const root = IDENT.exec(line)?.[0];
    if (!root || locals.has(root)) {
      out.push(line);
      continue;
    }
    const alias = /^([A-Za-z_][A-Za-z0-9_]*) = ([A-Za-z_][A-Za-z0-9_]*)$/.exec(line);
    if (alias && alias[2] !== 'nil') {
      out.push(`${table}.${alias[1]} = ${table}.${alias[2]}`);
    } else {
      out.push(`${table}.${line}`);
    }
  }
  return out.join('\n');
}

/**
 * A class's table (`local vector3 = {}`) and a global function of the same name
 * (`function vector3(x, y, z) end`) cannot share the name in Lua: the function would be
 * assigned to the local, and LuaLS would not know the global. The class's table and its
 * methods get another name (`vector3_class`); LuaLS still shows them by the class's name.
 */
export function fixShadowedClasses(text: string): string {
  let out = text.replace(/\r\n/g, '\n');
  const locals = [...out.matchAll(/^local ([A-Za-z_][A-Za-z0-9_]*) = \{\}$/gm)].map((m) => m[1]!);
  for (const name of locals) {
    if (!new RegExp(`^function ${name}\\(`, 'm').test(out)) continue;
    out = out
      .replace(new RegExp(`^local ${name} = \\{\\}$`, 'm'), `local ${name}_class = {}`)
      .replace(new RegExp(`^function ${name}([:.])`, 'gm'), `function ${name}_class$1`);
  }
  return out;
}

/** Drops a list of native names (`---| "NAME"`), if the definitions have one. */
export function withoutNameList(text: string): string {
  return text
    .split(/\r?\n/)
    .filter((line) => !line.startsWith('---| "'))
    .join('\n');
}

/** Points each native's `[Reference](docs/natives/X.md)` at its page on the documentation site. */
export function withNativeLinks(text: string, nativeUrl: string): string {
  return text.replace(
    /^---([A-Za-z0-9_]+) (`0x[0-9A-Fa-f]+`.*?)\[Reference\]\(docs\/natives\/[^)]*\)/gm,
    (_all, name: string, middle: string) =>
      `---${name} ${middle}[Reference](${nativeUrl.replace('{name}', name)})`,
  );
}

/** The class line and table of an environment, with what it inherits. */
function envHeader(env: { table: string; class: string }, parents: string[], doc: string): string {
  const inherit = parents.length ? ` : ${parents.join(', ')}` : '';
  return [`---${doc}`, `---@class ${env.class}${inherit}`, `${env.table} = {}`, ''].join('\n');
}

/**
 * The library: the server's globals as they are, and the in-game globals and the natives as
 * environment tables. `sources` maps the generated file names (server.lua, ingame.lua,
 * natives.lua) to their text.
 */
export function buildLibrary(sources: Record<string, string>, options: LibraryOptions): LibraryFile[] {
  const get = (name: string): string => {
    const text = sources[name];
    if (text === undefined) throw new Error(`the definitions have no ${name}`);
    return fixShadowedClasses(text);
  };
  const { ingame, lua } = ENVIRONMENTS;
  const banner = (what: string) =>
    `-- ${what}\n-- Made by the ROME VI extension from docs/api/lua; it is rewritten when the definitions change.\n`;

  const luaEnv = [
    '---@meta romevi-env-lua',
    banner("Lua's own globals, for the environment of in-game functions."),
    envHeader(lua, [], "Lua's own library."),
    ...LUA_GLOBALS.map((name) => `${lua.table}.${name} = ${name}`),
    '',
  ].join('\n');

  const nativesFile = withNativeLinks(withoutNameList(get('natives.lua')), options.nativeUrl);

  // The `---@meta` line must come first.
  const ingameFile = moveMetaFirst(
    [
      envHeader(ingame, [lua.class], 'What an in-game function finds in the player\'s game.'),
      toEnvironment(get('ingame.lua'), ingame.table, 'romevi-env-ingame'),
    ].join('\n'),
  );

  return [
    { name: 'romevi-server.lua', text: get('server.lua') },
    { name: 'romevi-env-lua.lua', text: luaEnv },
    { name: 'romevi-natives.lua', text: nativesFile },
    { name: 'romevi-env-ingame.lua', text: ingameFile },
    // What Pluto adds to Lua's own library, when the definitions have it.
    ...(sources['pluto.lua'] === undefined ? [] : [{ name: 'romevi-pluto.lua', text: get('pluto.lua') }]),
  ];
}

function moveMetaFirst(text: string): string {
  const lines = text.split('\n');
  const index = lines.findIndex((line) => line.startsWith('---@meta'));
  if (index <= 0) return text;
  const [meta] = lines.splice(index, 1);
  return [meta!, ...lines].join('\n');
}
