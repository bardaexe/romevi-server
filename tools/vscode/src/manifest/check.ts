// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// What no schema can say of a manifest (manifest.toml): whether the files it names are there, what
// a path, a name or a site may be, and what to write for a key that is no key. Said in the
// server's words: crates/romevi-script/src/manifest/ and crates/romevi-server/src/resources/catalog.rs
// are the rules. The kinds of values and the lengths of lists are the schema's.
import { Reference } from '../api';
import { Finding, FolderListing, lookup } from '../findings';
import { isManifestName } from '../folders';
import { MAX_LISTED_FILES, PICTURE, checkMovieName, checkPageFile, checkPagePath, checkResourceName, checkScriptPath, checkSite, globMatch, isGlob, isScriptFile, near } from '../rules';
import { Entry, Key, readKeys } from '../toml/scan';
import { ownKeys } from './parse';

type Place = { start: number; end: number };
type Add = (at: Place, severity: Finding['severity'], code: string, message: string) => void;

/** Why an entry of each list is refused, or undefined. `files` depends on the page: below. */
const ENTRY_RULES: Record<string, (value: string) => string | undefined> = {
  scripts: checkScriptPath,
  maps: (value) => checkScriptPath(value) ?? (isScriptFile(value) ? undefined : `\`${value}\` is not a .lua file; a map file returns a list of placements`),
  dependencies: checkResourceName,
  needs_mods: checkResourceName,
  gfx_movies: checkMovieName,
  dui_pages: checkPagePath,
  ui_sites: checkSite,
};

/** The lists whose entries are files of the resource, each by its name. */
const FILE_LISTS = ['scripts', 'maps', 'gfx_movies', 'dui_pages'];

/** What the server says of a key that is no more, instead of "unknown key". */
function goneKey(key: string): string | undefined {
  switch (key) {
    case 'server_scripts':
    case 'server_script':
      return `'${key}' is now 'scripts'`;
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

export function checkManifest(text: string, ref: Reference, folder: FolderListing | undefined): Finding[] {
  const findings: Finding[] = [];
  const add: Add = (at, severity, code, message) => findings.push({ start: at.start, end: at.end, severity, code, message });
  const keys = readKeys(text);
  checkKeys(keys, ref, add);
  const own = ownKeys(keys);
  const page = own.find((key) => key.name === 'ui_page')?.text;
  const entries = (list: string) => own.find((key) => key.name === list)?.list?.entries ?? [];
  const hasPage = page !== undefined || entries('dui_pages').length > 0;

  for (const [list, refuse] of Object.entries(ENTRY_RULES)) {
    for (const entry of entries(list)) checkEntry(list, entry, refuse, add);
  }
  const files = entries('files');
  for (const file of files) checkFile(file, hasPage, entries('scripts'), add);
  // Of `files`, those a script may read: patterns and a page's other files have their own limit.
  const data = files.filter(({ value }) => checkScriptPath(value) === undefined && !(hasPage && value.endsWith(PICTURE)));
  const count = entries('scripts').length + data.length;
  if (count > MAX_LISTED_FILES) {
    const at = own.find((key) => key.name === 'scripts' || key.name === 'files')!;
    add(at, 'error', 'too-many-files', `it lists ${count} files; a resource has at most ${MAX_LISTED_FILES} (the manifest is the 64th)`);
  }
  if (page) checkPage(page, folder, add);
  if (!folder) return findings;

  for (const list of FILE_LISTS) for (const entry of entries(list)) missing(folder, list, entry, add);
  for (const file of files) {
    if (!isGlob(file.value)) missing(folder, 'files', file, add);
    else if (hasPage && !folder.files.some((f) => globMatch(file.value, f))) {
      add(file, 'error', 'missing-file', `in \`files\`, \`${file.value}\` matches no file of the resource; the page would miss it`);
    }
  }
  for (const key of keys) {
    if (key.table === 'data_files' && key.name === 'file' && key.text) missing(folder, 'data_files', key.text, add);
  }
  return findings;
}

/** Keys that are not the manifest's, where there is more to say than that. */
function checkKeys(keys: Key[], ref: Reference, add: Add): void {
  const known = ref.api.manifest.map((key) => key.name);
  for (const key of keys) {
    if (key.table === '') {
      if (known.includes(key.name)) continue;
      const guess = near(key.name, known);
      const message = goneKey(key.name) ?? (guess && `unknown key '${key.name}' (did you mean '${guess}'?)`);
      if (message) add(key, 'error', 'unknown-key', message);
    } else if (known.includes(key.table) && known.includes(key.name)) {
      const line = key.table === 'data_files' ? '[[data_files]]' : `[${key.table}]`;
      add(key, 'error', 'key-below-table', `\`${key.name}\` is a key of the manifest, not of ${line}: write it above the ${line} line`);
    }
  }
}

function checkEntry(list: string, entry: Entry, refuse: (value: string) => string | undefined, add: Add): void {
  if (list === 'dui_pages' && entry.value.includes('://')) {
    add(entry, 'error', 'dui-page', `\`dui_pages\` names \`${entry.value}\`: a page on the web cannot be drawn into the world; ship the page's files with the resource`);
    return;
  }
  const why = refuse(entry.value);
  if (why) add(entry, 'error', 'entry', `in \`${list}\`, ${why}`);
}

/** An entry of `files`: patterns and files of any kind only with a page, over the game or drawn into the world. */
function checkFile(file: Entry, hasPage: boolean, scripts: Entry[], add: Add): void {
  const pageWhy = checkPageFile(file.value);
  const why = pageWhy ?? (hasPage ? undefined : checkScriptPath(file.value));
  if (pageWhy) add(file, 'error', 'entry', pageWhy);
  else if (why) add(file, 'error', 'entry', `in \`files\`, ${why}`);
  else if (isManifestName(file.value)) {
    add(file, 'error', 'manifest-listed', `\`files\` lists ${file.value}; leave it out: players never get the manifest`);
  } else if (scripts.some((script) => script.value === file.value)) {
    // The server takes it, and leaves its scripts out of what players get.
    add(file, 'hint', 'server-file-shared', `${file.value} is a script; scripts are never sent to players, listed in \`files\` or not`);
  }
}

function checkPage(page: Entry, folder: FolderListing | undefined, add: Add): void {
  if (page.value.includes('://')) {
    add(page, 'error', 'ui-page', `\`ui_page\` is \`${page.value}\`: a page on the web cannot be a resource's page; ship the page's files with the resource`);
    return;
  }
  const why = checkPagePath(page.value);
  if (why) {
    add(page, 'error', 'entry', `in \`ui_page\`, ${why}`);
    return;
  }
  const found = folder ? lookup(folder, page.value) : 'exact';
  if (!found) {
    add(page, 'error', 'missing-file', `\`ui_page\` is ${page.value}, which does not exist in the resource's folder; build the page first if it comes from a bundler (npm run build), and name the built index.html`);
  } else if (found !== 'exact') {
    add(page, 'warning', 'file-case', `\`ui_page\` is ${page.value}, but the file is ${found.other}: on Linux servers the names must match exactly`);
  }
}

/** Says so when `folder` has no file of the entry's name; one that is refused already is left. */
function missing(folder: FolderListing, list: string, entry: Entry, add: Add): void {
  if (checkPagePath(entry.value) || isManifestName(entry.value)) return;
  const found = lookup(folder, entry.value);
  if (!found) {
    add(entry, 'error', 'missing-file', `\`${list}\` names ${entry.value}, which does not exist in the resource's folder`);
  } else if (found !== 'exact') {
    add(entry, 'warning', 'file-case', `\`${list}\` names ${entry.value}, but the file is ${found.other}: on Linux servers the names must match exactly`);
  }
}
