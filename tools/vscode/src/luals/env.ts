// The LuaLS library this extension installs, made from the generated definition files
// (docs/api/lua). LuaLS's globals are the same for every file of a workspace, so only the
// server's globals stay globals; the in-game, legacy and native globals become fields of
// environment tables (`_INGAME`, `_LEGACY`, `_NATIVES`) that the LuaLS plugin (luals/plugin.lua)
// hands to in-game function bodies and legacy client scripts as their `_ENV`.

/** The environment tables, by the definition file they are made from. */
export const ENVIRONMENTS = {
  ingame: { table: '_INGAME', class: 'romevi.env.ingame' },
  legacy: { table: '_LEGACY', class: 'romevi.env.legacy' },
  natives: { table: '_NATIVES', class: 'romevi.env.natives' },
  lua: { table: '_LUA', class: 'romevi.env.lua' },
} as const;

/** What an environment also has: Lua's own library, as ROME VI's scripts find it. */
const LUA_GLOBALS = [
  'assert', 'collectgarbage', 'error', 'getmetatable', 'ipairs', 'load', 'next', 'pairs', 'pcall',
  'rawequal', 'rawget', 'rawlen', 'rawset', 'require', 'select', 'setmetatable', 'tonumber',
  'tostring', 'type', 'xpcall', '_VERSION', 'coroutine', 'math', 'string', 'table', 'utf8', 'os',
  'debug', 'print',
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

/** Drops the long list of native names (`---| "NAME"`): the extension completes them itself. */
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
 * The library: the server's globals as they are, and the in-game, legacy and native globals
 * as environment tables. `sources` maps the generated file names (server.lua, ingame.lua,
 * legacy.lua, natives.lua) to their text.
 */
export function buildLibrary(sources: Record<string, string>, options: LibraryOptions): LibraryFile[] {
  const get = (name: string): string => {
    const text = sources[name];
    if (text === undefined) throw new Error(`the definitions have no ${name}`);
    return fixShadowedClasses(text);
  };
  const { ingame, legacy, natives, lua } = ENVIRONMENTS;
  const banner = (what: string) =>
    `-- ${what}\n-- Made by the ROME VI extension from docs/api/lua; it is rewritten when the definitions change.\n`;

  const luaEnv = [
    '---@meta romevi-env-lua',
    banner("Lua's own globals, for the environments of in-game functions and legacy client scripts."),
    envHeader(lua, [], "Lua's own library."),
    ...LUA_GLOBALS.map((name) => `${lua.table}.${name} = ${name}`),
    '',
  ].join('\n');

  const nativesText = withNativeLinks(withoutNameList(get('natives.lua')), options.nativeUrl);
  const nativesEnv = [
    envHeader(natives, [], "The game's natives, by either spelling."),
    toEnvironment(nativesText, natives.table, 'romevi-env-natives'),
  ].join('\n');
  // The `---@meta` line must come first.
  const nativesFile = moveMetaFirst(nativesEnv);

  const ingameFile = moveMetaFirst(
    [
      envHeader(ingame, [natives.class, lua.class], 'What an in-game function finds in the player\'s game.'),
      toEnvironment(get('ingame.lua'), ingame.table, 'romevi-env-ingame'),
    ].join('\n'),
  );
  const legacyFile = moveMetaFirst(
    [
      envHeader(legacy, [natives.class, lua.class], 'What a legacy client script finds in the player\'s game.'),
      toEnvironment(get('legacy.lua'), legacy.table, 'romevi-env-legacy'),
    ].join('\n'),
  );

  return [
    { name: 'romevi-server.lua', text: get('server.lua') },
    { name: 'romevi-env-lua.lua', text: luaEnv },
    { name: 'romevi-env-natives.lua', text: nativesFile },
    { name: 'romevi-env-ingame.lua', text: ingameFile },
    { name: 'romevi-env-legacy.lua', text: legacyFile },
  ];
}

function moveMetaFirst(text: string): string {
  const lines = text.split('\n');
  const index = lines.findIndex((line) => line.startsWith('---@meta'));
  if (index <= 0) return text;
  const [meta] = lines.splice(index, 1);
  return [meta!, ...lines].join('\n');
}
