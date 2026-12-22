// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The LuaLS settings a ROME VI workspace gets for Pluto, from what the installed LuaLS knows
// (the enums of its package.json). No VS Code here, so the tests read them.

/** Pluto 0.14 is built on Lua 5.5; a LuaLS that does not know 5.5 reads it as 5.4. */
export const RUNTIME_VERSION = 'Lua 5.5';
export const RUNTIME_VERSION_BEFORE = 'Lua 5.4';

/**
 * The symbols of LuaLS's `Lua.runtime.nonstandardSymbol` that are Pluto's, with the same
 * meaning. Not `||`, `&&`, `//` (comments), `~=` (LuaLS's xor assignment: Pluto's `~=` is
 * "not equal", as Lua's) and the others Pluto does not have.
 */
export const PLUTO_SYMBOLS = [
  '!=', '!', 'continue', '+=', '-=', '*=', '/=', '//=', '%=', '^=', '|=', '&=', '<<=', '>>=', '..=',
  '??', '?.', '?[', '?:', 'ternary', '->', '|lambda|', 'number_underscore',
];

/** Where `require` looks, for go to definition: `.pluto` before `.lua`, as the server does. */
export const RUNTIME_PATH = ['?.pluto', '?/init.pluto', '?.lua', '?/init.lua'];

/** Lua's libraries ROME VI's scripts do not have. */
export const BUILTIN = { io: 'disable', debug: 'disable', package: 'disable' } as const;

/** `.pluto` files are language `lua`: wins over any other extension that claims them. */
export const FILE_ASSOCIATIONS = { '*.pluto': 'lua' } as const;

/** The runtime version to use, given the versions the installed LuaLS lists (if read). */
export function runtimeVersion(known: readonly string[] | undefined): string {
  return known?.includes(RUNTIME_VERSION) ? RUNTIME_VERSION : RUNTIME_VERSION_BEFORE;
}

/** Pluto's symbols the installed LuaLS lists; all of them when its list could not be read. */
export function nonstandardSymbols(known: readonly string[] | undefined): string[] {
  return known ? PLUTO_SYMBOLS.filter((symbol) => known.includes(symbol)) : [...PLUTO_SYMBOLS];
}

/** A setting's enum in an extension's package.json (`contributes.configuration`, one or a list). */
export function settingEnum(packageJson: unknown, setting: string, items = false): string[] | undefined {
  const contributes = (packageJson as { contributes?: { configuration?: unknown } } | undefined)?.contributes;
  const configuration = contributes?.configuration;
  const sections = Array.isArray(configuration) ? configuration : configuration ? [configuration] : [];
  for (const section of sections as { properties?: Record<string, { enum?: unknown; items?: { enum?: unknown } }> }[]) {
    const property = section.properties?.[setting];
    const values = items ? property?.items?.enum : property?.enum;
    if (Array.isArray(values)) return values.filter((v): v is string => typeof v === 'string');
  }
  return undefined;
}
