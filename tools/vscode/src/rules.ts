// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The server's rules for names, paths and sites, as crates/romevi-session/src/resource.rs and
// nui/ (paths.rs, sites.rs) write them, with the same words. Kept in step by tests on the shipped
// examples and by reading those files when they change.

/** Script and data paths: what `scripts` and (without a page) `files` take. */
const SCRIPT_EXTENSIONS = ['.lua', '.json', '.txt', '.png'];
/** A picture's extension: in a resource with a page the pictures are the page's, not the scripts'. */
export const PICTURE = '.png';

/** The extension of a script (and of a map). */
const LUA_EXTENSION = '.lua';
/** An extension no file of a resource may have: Pluto is the language of the `.lua` files. */
const NOT_READ = '.pluto';

/** Whether a path names a script by its extension. */
export function isScriptFile(path: string): boolean {
  return path.endsWith(LUA_EXTENSION);
}

/** Why a path that ends in NOT_READ is refused (resource.rs `check_not_read`), or undefined. */
function checkNotRead(path: string): string | undefined {
  if (!path.endsWith(NOT_READ)) return undefined;
  return `\`${path}\` ends in ${NOT_READ}, which is not read: rename the file to \`${path.slice(0, -NOT_READ.length)}${LUA_EXTENSION}\`, and its name here`;
}

function deviceName(part: string): boolean {
  const stem = (part.split('.')[0] ?? '').toUpperCase();
  return (
    ['CON', 'PRN', 'AUX', 'NUL'].includes(stem) ||
    (stem.length === 4 && (stem.startsWith('COM') || stem.startsWith('LPT')) && /[1-9]/.test(stem[3]!))
  );
}

/** Why a script path is refused (resource.rs `check_path`), or undefined. */
export function checkScriptPath(path: string): string | undefined {
  if (path.length > 192) return `\`${path}\` is longer than 192 characters`;
  if (path.startsWith('@')) {
    return `\`${path}\` names another resource's file; ROME VI does not load \`@resource/file\` paths: add \`dependency\` on that resource and use its exports`;
  }
  if (/[*?]/.test(path)) {
    return `\`${path}\` uses wildcards; list each file by its name (\`client/main.lua\`). Only the \`files\` of a resource with \`ui_page\` may be patterns`;
  }
  for (const part of path.split('/')) {
    if (part === '') return `\`${path}\` has an empty folder name (a leading, trailing or doubled \`/\`)`;
    if (part === '.' || part === '..') {
      return `\`${path}\` uses \`.\` or \`..\`; paths are relative to the resource's folder and stay inside it`;
    }
    const bad = [...part].find((c) => !/[A-Za-z0-9._-]/.test(c));
    if (bad !== undefined) return `\`${path}\` contains \`${bad}\`; paths use letters, digits, \`.\`, \`_\`, \`-\` and \`/\` only`;
    if (part.endsWith('.')) return `\`${path}\` has a name ending in \`.\`, which Windows cannot store`;
  }
  const notRead = checkNotRead(path);
  if (notRead) return notRead;
  if (!SCRIPT_EXTENSIONS.some((ext) => path.endsWith(ext))) {
    return `\`${path}\` is not a .lua, .json, .txt or .png file; scripts and their data are only those. A page's files (HTML, CSS, JavaScript, images, fonts) go in \`files\` of a resource with \`ui_page\``;
  }
  if (path.split('/').some(deviceName)) return `\`${path}\` uses a Windows device name (CON, PRN, AUX, NUL, COM1-9, LPT1-9)`;
  return undefined;
}

/** Why a page's file path is refused (nui/paths.rs `check_path`), or undefined. */
export function checkPagePath(path: string): string | undefined {
  if (path.length > 192) return `\`${path}\` is longer than 192 characters`;
  if (path.startsWith('@')) {
    return `\`${path}\` names another resource's file; ROME VI does not load \`@resource/file\` paths: add \`dependency\` on that resource and use its exports`;
  }
  for (const c of path) {
    if (c === '*' || c === '?') {
      return `\`${path}\` uses wildcards; list each file by its name (\`client/main.lua\`). Only the \`files\` of a resource with \`ui_page\` may be patterns`;
    }
    if (/[\x00-\x1f\x7f\\:"<>|]/.test(c)) {
      return `\`${path}\` contains \`${c}\`; paths use letters, digits, \`.\`, \`_\`, \`-\` and \`/\` only`;
    }
  }
  for (const part of path.split('/')) {
    if (part === '') return `\`${path}\` has an empty folder name (a leading, trailing or doubled \`/\`)`;
    if (part === '.' || part === '..') {
      return `\`${path}\` uses \`.\` or \`..\`; paths are relative to the resource's folder and stay inside it`;
    }
    if (part.endsWith('.') || part.endsWith(' ')) return `\`${path}\` has a name ending in \`.\`, which Windows cannot store`;
    if (deviceName(part)) return `\`${path}\` uses a Windows device name (CON, PRN, AUX, NUL, COM1-9, LPT1-9)`;
  }
  return checkNotRead(path);
}

/** Why a `files` entry is refused as a page's file or pattern (manifest.rs), or undefined. */
export function checkPageFile(value: string): string | undefined {
  const plain = value.replace(/\*/g, 'x');
  if (value.includes('***') || plain === '') return `in \`files\`, \`${value}\` is not a pattern ROME VI reads`;
  const why = checkPagePath(plain);
  return why === undefined ? undefined : `in \`files\`, ${why.replace(`\`${plain}\``, `\`${value}\``)}`;
}

/** Why a resource name is refused (resource.rs `check_name`), or undefined. */
export function checkResourceName(name: string): string | undefined {
  if (name === '') return 'a resource name cannot be empty';
  if (name.length > 64) return `\`${name}\` is longer than 64 characters`;
  const bad = [...name].find((c) => !/[a-z0-9_-]/.test(c));
  if (bad !== undefined) {
    const lower = name.toLowerCase();
    if (/[A-Z]/.test(bad) && checkResourceName(lower) === undefined) {
      return `\`${name}\` has capital letters; resource names are lowercase (rename the folder to \`${lower}\`)`;
    }
    return `\`${name}\` contains \`${bad}\`; resource names use lowercase letters, digits, \`_\` and \`-\` only`;
  }
  return undefined;
}

/** Whether a name is a `[category]` (catalog.rs `is_category`). */
export function isCategory(name: string): boolean {
  return (
    name.length > 2 &&
    name.length <= 66 &&
    name.startsWith('[') &&
    name.endsWith(']') &&
    !/[[\]/\\"']/.test(name.slice(1, -1)) &&
    !/[\x00-\x1f\x7f]/.test(name)
  );
}

/** The most scripts and data files a manifest lists (romevi-script manifest/mod.rs `FILES`). */
export const MAX_LISTED_FILES = 63;
/** The most game movies a resource lists (romevi-session gfx/limits.rs `MAX_LISTED`). */
export const MAX_MOVIES = 8;

/** Why a game movie is refused by its name (gfx/mod.rs `check_name`), or undefined. */
export function checkMovieName(path: string): string | undefined {
  if (!/\.(gfx|swf)$/i.test(path)) return `\`${path}\` is not a movie: its name ends in .gfx or .swf`;
  return checkPagePath(path);
}

/** The most sites a page may reach. */
export const MAX_SITES = 32;
/** The most pages a resource draws into the world (romevi-session nui/limits.rs). */
export const MAX_DUI_PAGES = 32;

/** Why a `ui_sites` entry is refused (nui/sites.rs `check_site`), or undefined. */
export function checkSite(site: string): string | undefined {
  const refuse = (why: string) => `\`${site}\` ${why}`;
  const lower = site.trim().toLowerCase();
  if (!lower.startsWith('https://')) return refuse('is not https://<host>: a page reaches sites over https only');
  let rest = lower.slice('https://'.length);
  if (rest.endsWith('/')) rest = rest.slice(0, -1);
  if (/[/?#@]/.test(rest)) return refuse('has more than a host: write the site alone, without a path');
  let host = rest;
  const colon = rest.lastIndexOf(':');
  if (colon >= 0) {
    const port = rest.slice(colon + 1);
    const n = /^[0-9]+$/.test(port) ? Number(port) : NaN;
    if (!(n > 0 && n <= 65535)) return refuse('has a port that is not a number from 1 to 65535');
    host = rest.slice(0, colon);
  }
  const name = host.startsWith('*.') ? host.slice(2) : host;
  const labels = name.split('.');
  const labelOk = (label: string) =>
    label.length > 0 && label.length <= 63 && !label.startsWith('-') && !label.endsWith('-') && /^[a-z0-9-]+$/.test(label);
  if (name.length > 253 || labels.length < 2 || !labels.every(labelOk)) {
    return refuse('is not a host name on the web (like https://cdn.example.com)');
  }
  const digits = (label: string) => /^[0-9]+$/.test(label);
  if (labels.every(digits) || digits(labels[labels.length - 1]!)) {
    return refuse('is an address in digits: name the site instead');
  }
  if (['localhost', 'local', 'lan', 'internal', 'home', 'corp', 'intranet', 'arpa'].includes(labels[labels.length - 1]!)) {
    return refuse('is a name of this machine or its network, which pages cannot reach');
  }
  return undefined;
}

/** Whether a page's `files` pattern matches a path (nui/paths.rs `glob`): `*` within a folder, `**` across. */
export function globMatch(pattern: string, path: string): boolean {
  const memo = new Map<string, boolean>();
  const go = (p: number, s: number): boolean => {
    const key = `${p},${s}`;
    const known = memo.get(key);
    if (known !== undefined) return known;
    let result: boolean;
    if (p === pattern.length) {
      result = s === path.length;
    } else if (pattern.startsWith('**/', p)) {
      result = go(p + 3, s);
      for (let i = s; !result && i < path.length; i++) if (path[i] === '/') result = go(p + 3, i + 1);
    } else if (pattern.startsWith('**', p)) {
      result = false;
      for (let i = s; !result && i <= path.length; i++) result = go(p + 2, i);
    } else if (pattern[p] === '*') {
      result = false;
      for (let i = s; !result && i <= path.length; i++) {
        if (i > s && path[i - 1] === '/') break;
        result = go(p + 1, i);
      }
    } else {
      result = path[s] === pattern[p] && go(p + 1, s + 1);
    }
    memo.set(key, result);
    return result;
  };
  return go(0, 0);
}

export function isGlob(pattern: string): boolean {
  return pattern.includes('*');
}

/** Edit distance, for "did you mean". */
export function distance(a: string, b: string): number {
  const row = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 0; i < a.length; i++) {
    let previous = row[0]!;
    row[0] = i + 1;
    for (let j = 0; j < b.length; j++) {
      const next = Math.min(row[j + 1]! + 1, row[j]! + 1, previous + (a[i] === b[j] ? 0 : 1));
      previous = row[j + 1]!;
      row[j + 1] = next;
    }
  }
  return row[b.length]!;
}

/** The closest of `names` to a mistyped one, if one is near (manifest.rs `near`). */
export function near(word: string, names: Iterable<string>): string | undefined {
  let best: [number, string] | undefined;
  for (const name of names) {
    const d = distance(word, name);
    if (d <= Math.max(2, Math.floor(name.length / 4)) && (!best || d < best[0] || (d === best[0] && name < best[1]))) {
      best = [d, name];
    }
  }
  return best?.[1];
}
