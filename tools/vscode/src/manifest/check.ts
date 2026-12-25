// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// What the server would say about a manifest (manifest.pluto or manifest.lua), said in the
// editor: refusals as errors, the notes it logs as warnings. crates/romevi-script/src/manifest/
// and crates/romevi-server/src/resources/catalog.rs are the rules.
import { Reference } from '../api';
import { Finding, FolderListing, lookup } from '../findings';
import { BOTH_MANIFESTS, MANIFEST_LUA, MANIFEST_PLUTO, isManifestName } from '../folders';
import { LUA_EXTENSIONS, MAX_DUI_PAGES, MAX_LISTED_FILES, MAX_MOVIES, MAX_SITES, PICTURE, checkMovieName, checkPageFile, checkPagePath, checkResourceName, checkScriptPath, checkSite, globMatch, isGlob, isScriptFile, near } from '../rules';
import { COMPATIBLE_MODE, COMPATIBLE_VALUES, ManifestCall, ManifestValue, ParsedManifest } from './parse';

const LISTS: Record<string, string> = {
  scripts: 'script',
  files: 'file',
  dependencies: 'dependency',
  maps: 'map',
  gfx_movies: 'gfx_movie',
};

/** A list's entry as the server shows one when it is given something else. */
const SAMPLES: Record<string, string> = { dependencies: 'other', gfx_movies: 'hud/speed.gfx' };

const SCRIPT_LISTS = new Set(['scripts', 'maps']);

/** The lists whose entries are named without their extension, so `x.pluto` and `x.lua` clash. */
const STEM_LISTS = ['scripts', 'maps'];

/** The keys that take one quoted text. */
const TEXTS = new Set(['description', 'author', 'version']);

/**
 * A key's own name. `compatible_mode` is known even to definitions made before it (a reference
 * of an older server); the server of this extension reads it.
 */
function canonical(ref: Reference, key: string): string | undefined {
  return ref.manifestKeys.get(key)?.name ?? (key === COMPATIBLE_MODE ? COMPATIBLE_MODE : undefined);
}

/** Every key name the manifest takes, for "did you mean". */
function keyNames(ref: Reference): string[] {
  const names = [...ref.manifestKeys.keys()];
  return names.includes(COMPATIBLE_MODE) ? names : [...names, COMPATIBLE_MODE];
}

/** What the server says of a key that is no more, instead of "unknown key". */
export function goneKey(key: string): string | undefined {
  switch (key) {
    case 'server_scripts':
    case 'server_script':
      return `'${key}' is now '${key.replace('server_', '')}'`;
    case 'shared_scripts':
    case 'shared_script':
      return `'${key}' is gone: list those scripts first in 'scripts'`;
    case 'client_scripts':
    case 'client_script':
    case 'legacy_client_scripts':
      return `'${key}' is gone: a resource's scripts run on the server, and what runs in players' games is an in-game function`;
    default:
      return undefined;
  }
}

export function checkManifest(parsed: ParsedManifest, ref: Reference, folder: FolderListing | undefined): Finding[] {
  const findings: Finding[] = [];
  const add = (at: { start: number; end: number }, severity: Finding['severity'], code: string, message: string, unnecessary = false) =>
    findings.push({ start: at.start, end: at.end, severity, code, message, unnecessary });

  const entries: Record<string, { value: string; at: { start: number; end: number } }[]> = {};
  let page: { value: string; at: { start: number; end: number } } | undefined;
  const drawn: { value: string; at: { start: number; end: number } }[] = [];
  let sites = 0;
  let sitesAt: { start: number; end: number } | undefined;
  const names = keyNames(ref);
  let compatibleAt: { start: number; end: number } | undefined;

  for (const call of parsed.calls) {
    const keyAt = { start: call.keyStart, end: call.keyEnd };
    const known = canonical(ref, call.key);
    if (!known) {
      const guess = near(call.key, names);
      const message = goneKey(call.key) ?? (guess ? `unknown key '${call.key}' (did you mean '${guess}'?)` : `unknown key '${call.key}'`);
      add(keyAt, 'error', 'unknown-key', message);
      continue;
    }
    const name = known;
    if (name in LISTS) checkList(call, name, entries, add);
    else if (name === COMPATIBLE_MODE) {
      const value = call.values[0];
      const text = value?.kind === 'string' && call.values.length === 1 ? value.strings[0]!.value : undefined;
      if (!value || text === undefined || !COMPATIBLE_VALUES.includes(text)) {
        add(value ?? keyAt, 'error', 'compatible-mode', `\`${COMPATIBLE_MODE}\` is 'on' or 'off', not ${text === undefined ? describe(value) : `'${text}'`}`);
      } else if (compatibleAt) {
        add(keyAt, 'error', 'compatible-mode', `\`${COMPATIBLE_MODE}\` is set twice`);
      }
      compatibleAt ??= keyAt;
    } else if (TEXTS.has(name)) {
      const value = call.values[0];
      if (!value || value.kind !== 'string' || call.values.length !== 1) {
        add(value ?? keyAt, 'error', 'text-value', `\`${call.key}\` takes one quoted text, not ${describe(value)}`);
      }
    } else if (name === 'ui_page') {
      const value = call.values[0];
      const path = value?.kind === 'string' ? value.strings[0]!.value : undefined;
      if (!value || path === undefined) {
        add(value ?? keyAt, 'error', 'ui-page', `\`ui_page\` takes a quoted file name ('ui/index.html'), not ${describe(value)}`);
      } else if (path.includes('://')) {
        add(value, 'error', 'ui-page', `\`ui_page\` is \`${path}\`: a page on the web cannot be a resource's page; ship the page's files with the resource`);
      } else if (page) {
        add(value, 'error', 'ui-page', '`ui_page` is set twice; a resource has one page');
      } else {
        const why = checkPagePath(path);
        if (why) add(value, 'error', 'path', `in \`ui_page\`, ${why}`);
        page = { value: path, at: { start: value.start, end: value.end } };
      }
    } else if (call.key === 'dui_page' || call.key === 'dui_pages') {
      checkDrawnPages(call, drawn, add);
    } else if (name === 'ui_sites') {
      sitesAt ??= keyAt;
      for (const value of call.values) {
        if (value.kind === 'other' || value.others.length) {
          add(value, 'error', 'ui-sites', `\`${call.key}\` takes sites in quotes ({ 'https://cdn.example.com' }), not ${describe(value)}`);
        }
        for (const s of value.strings) {
          const why = checkSite(s.value);
          if (why) add(s, 'error', 'ui-sites', `in \`${call.key}\`, ${why}`);
          sites++;
          if (sites === MAX_SITES + 1) add(s, 'error', 'ui-sites', `a page reaches at most ${MAX_SITES} sites`);
        }
      }
    }
  }

  // The order the server checks things in does not matter here: every problem is shown.
  const hasPage = page !== undefined || drawn.length > 0;
  if (sites > 0 && !hasPage && sitesAt) {
    add(sitesAt, 'warning', 'ui-sites', '`ui_sites` does nothing without `ui_page` or `dui_pages`; ignored', true);
  }

  const movies = new Set<string>();
  for (const movie of entries.gfx_movies ?? []) {
    const known = movies.size;
    movies.add(movie.value);
    if (known === MAX_MOVIES && movies.size > known) add(movie.at, 'error', 'gfx-movies', `a resource lists at most ${MAX_MOVIES} game movies`);
  }

  // `files` entries: patterns and page files only with a page, over the game or drawn into the world.
  for (const file of entries.files ?? []) {
    const pageWhy = checkPageFile(file.value);
    if (pageWhy) {
      add(file.at, 'error', 'path', pageWhy);
      continue;
    }
    if (!hasPage) {
      const why = checkScriptPath(file.value);
      if (why) add(file.at, 'error', 'path', `in \`files\`, ${why}`);
    }
  }

  const server = new Set((entries.scripts ?? []).map((e) => e.value));
  for (const [list, items] of Object.entries(entries)) {
    for (const item of items) {
      if (isManifestName(item.value) && list !== 'dependencies') {
        add(item.at, 'error', 'manifest-listed', `\`${list}\` lists ${item.value}; leave it out: the server makes the players' copy itself`);
      } else if (list === 'files' && server.has(item.value)) {
        // The server takes it, and leaves its scripts out of what players get.
        add(item.at, 'hint', 'server-file-shared', `${item.value} is a script; scripts are never sent to players, listed in \`files\` or not`);
      }
    }
  }

  for (const list of STEM_LISTS) bothExtensions(list, entries[list] ?? [], add);

  // Of `files`, those a script may read: patterns and a page's other files have their own limit.
  const data = (entries.files ?? []).filter((file) => checkScriptPath(file.value) === undefined && !(hasPage && file.value.endsWith(PICTURE)));
  const count = (entries.scripts ?? []).length + data.length;
  if (count > MAX_LISTED_FILES) {
    const first = parsed.calls[0];
    add(first ? { start: first.keyStart, end: first.keyEnd } : { start: 0, end: 0 }, 'error', 'too-many-files',
      `it lists ${count} files; a resource has at most ${MAX_LISTED_FILES} (the manifest is the 64th)`);
  }

  if (folder) {
    if (folder.files.includes(MANIFEST_PLUTO) && folder.files.includes(MANIFEST_LUA)) {
      const first = parsed.calls[0];
      add(first ? { start: first.keyStart, end: first.keyEnd } : { start: 0, end: 0 }, 'error', 'both-manifests', BOTH_MANIFESTS);
    }
    for (const list of ['scripts', 'files', 'maps', 'gfx_movies']) {
      for (const item of entries[list] ?? []) {
        if (isManifestName(item.value)) continue;
        if (list === 'files' && isGlob(item.value)) {
          if (hasPage && !folder.files.some((f) => globMatch(item.value, f))) {
            add(item.at, 'error', 'missing-file', `in \`files\`, \`${item.value}\` matches no file of the resource; the page would miss it`);
          }
          continue;
        }
        missing(folder, list, item, add);
      }
    }
    for (const item of drawn) if (!checkPagePath(item.value)) missing(folder, 'dui_pages', item, add);
    if (page && !checkPagePath(page.value)) {
      const found = lookup(folder, page.value);
      if (!found) {
        add(page.at, 'error', 'missing-file', `\`ui_page\` is ${page.value}, which does not exist in the resource's folder; build the page first if it comes from a bundler (npm run build), and name the built index.html`);
      } else if (found !== 'exact') {
        add(page.at, 'warning', 'file-case', `\`ui_page\` is ${page.value}, but the file is ${found.other}: on Linux servers the names must match exactly`);
      }
    }
  }
  return findings;
}

/**
 * A script or map named twice, once `.pluto` and once `.lua`: the server refuses the manifest,
 * since `require('lib.util')` could mean either file.
 */
function bothExtensions(list: string, items: { value: string; at: { start: number; end: number } }[], add: Add): void {
  const byStem = new Map<string, string>();
  for (const item of items) {
    const extension = LUA_EXTENSIONS.find((ext) => item.value.endsWith(ext));
    if (!extension) continue;
    const stem = item.value.slice(0, -extension.length);
    const other = byStem.get(stem);
    if (other !== undefined && other !== item.value) {
      const [pluto, lua] = other.endsWith('.pluto') ? [other, item.value] : [item.value, other];
      add(item.at, 'error', 'both-extensions', `\`${list}\` lists both \`${pluto}\` and \`${lua}\`: \`require('${stem.replace(/\//g, '.')}')\` could mean either; remove one`);
    } else {
      byStem.set(stem, item.value);
    }
  }
}

type Add = (at: { start: number; end: number }, severity: Finding['severity'], code: string, message: string, unnecessary?: boolean) => void;

function missing(folder: FolderListing, list: string, item: { value: string; at: { start: number; end: number } }, add: Add): void {
  const found = lookup(folder, item.value);
  if (!found) {
    add(item.at, 'error', 'missing-file', `\`${list}\` names ${item.value}, which does not exist in the resource's folder`);
  } else if (found !== 'exact') {
    add(item.at, 'warning', 'file-case', `\`${list}\` names ${item.value}, but the file is ${found.other}: on Linux servers the names must match exactly`);
  }
}

/** `dui_page` and `dui_pages`: the pages the resource may draw into the world (manifest/install.rs). */
function checkDrawnPages(call: ManifestCall, drawn: { value: string; at: { start: number; end: number } }[], add: Add): void {
  for (const value of call.values) {
    if (value.kind === 'other' || value.others.length) {
      add(value, 'error', 'dui-page', `\`${call.key}\` takes quoted file names ('ui/sign.html'), not ${describe(value)}`);
    }
    for (const s of value.strings) {
      if (s.value.includes('://')) {
        add(s, 'error', 'dui-page', `\`${call.key}\` names \`${s.value}\`: a page on the web cannot be drawn into the world; ship the page's files with the resource`);
        continue;
      }
      const why = checkPagePath(s.value);
      if (why) add(s, 'error', 'path', `in \`${call.key}\`, ${why}`);
      if (drawn.some((page) => page.value === s.value)) continue;
      drawn.push({ value: s.value, at: { start: s.start, end: s.end } });
      if (drawn.length === MAX_DUI_PAGES + 1) add(s, 'error', 'dui-page', `a resource draws at most ${MAX_DUI_PAGES} pages into the world`);
    }
  }
}

function checkList(
  call: ManifestCall,
  list: string,
  entries: Record<string, { value: string; at: { start: number; end: number } }[]>,
  add: Add,
): void {
  const singular = LISTS[list]!;
  const into = (entries[list] ??= []);
  for (const value of call.values) {
    if (value.kind === 'other' || (value.kind === 'list' && value.others.length)) {
      const what = value.kind === 'other' ? describe(value) : 'a value that is not a quoted name';
      add(value, 'error', 'list-value', `\`${singular}\` takes a quoted name ('${SAMPLES[list] ?? 'file.pluto'}') or a list ({ 'a', 'b' }), not ${what}`);
    }
    if (value.strings.length > 64) {
      add(value, 'error', 'list-size', `\`${list}\` lists ${value.strings.length} entries at once; at most 64`);
    }
    for (const s of value.strings) {
      const at = { start: s.start, end: s.end };
      if (list === 'dependencies') {
        const why = checkResourceName(s.value);
        if (why) add(at, 'error', 'name', `in \`dependencies\`, ${why}`);
      } else if (SCRIPT_LISTS.has(list)) {
        const why = checkScriptPath(s.value);
        if (why) add(at, 'error', 'path', `in \`${list}\`, ${why}`);
        else if (list === 'maps' && !isScriptFile(s.value)) {
          add(at, 'error', 'path', `in \`maps\`, \`${s.value}\` is not a .pluto or .lua file; a map file returns a list of placements`);
        }
      } else if (list === 'gfx_movies') {
        const why = checkMovieName(s.value);
        if (why) add(at, 'error', 'path', `in \`${call.key}\`, ${why}`);
      }
      into.push({ value: s.value, at });
    }
  }
}

function describe(value: ManifestValue | undefined): string {
  if (!value) return 'nothing (nil)';
  if (value.kind === 'list') return 'a table';
  const first = value.others[0];
  if (!first) return 'a value of another kind';
  if (first.kind === 'number') return 'a number';
  if (first.value === 'true' || first.value === 'false') return 'a boolean';
  if (first.value === 'nil') return 'nothing (nil)';
  if (first.value === 'function') return 'a function';
  return 'a value of another kind';
}

/** Where the cursor is in a manifest, for completion: at a key, or in a list's quoted name. */
export function keyCompletions(ref: Reference): { name: string; summary: string; status: string }[] {
  const seen = new Set<string>();
  const out: { name: string; summary: string; status: string }[] = [];
  for (const key of ref.api.manifest) {
    for (const name of [key.name, ...key.aliases]) {
      if (seen.has(name)) continue;
      seen.add(name);
      out.push({ name, summary: key.summary, status: key.status });
    }
  }
  if (!seen.has(COMPATIBLE_MODE)) out.push({ name: COMPATIBLE_MODE, summary: COMPATIBLE_SUMMARY, status: 'read' });
  return out;
}

/** What `compatible_mode` does, for definitions that do not describe it yet. */
export const COMPATIBLE_SUMMARY =
  "'on' makes Pluto's keywords (class, switch, enum, new, parent, export, continue) plain names in every script of the resource; 'off' (the default) is plain Pluto";
