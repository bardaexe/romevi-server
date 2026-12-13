// What the server would say about a manifest.lua, said in the editor: refusals as errors,
// the notes it logs as warnings. crates/romevi-script/src/manifest.rs and
// crates/romevi-server/src/resources/catalog.rs are the rules.
import { Reference } from '../api';
import { Finding, FolderListing, lookup } from '../findings';
import { MAX_SITES, checkPageFile, checkPagePath, checkResourceName, checkScriptPath, checkSite, globMatch, isGlob, near } from '../rules';
import { ManifestCall, ManifestValue, ParsedManifest } from './parse';

const LISTS: Record<string, string> = {
  client_scripts: 'client_script',
  server_scripts: 'server_script',
  shared_scripts: 'shared_script',
  files: 'file',
  dependencies: 'dependency',
};

const SCRIPT_LISTS = new Set(['client_scripts', 'server_scripts', 'shared_scripts']);

function canonical(ref: Reference, key: string): string | undefined {
  return ref.manifestKeys.get(key)?.name;
}

/** What `ignored-with-note` keys are told: the reason, from the reference's summary. */
function ignoredReason(summary: string): string {
  // "Ignored, with a warning: exports are registered from scripts with ..."
  const m = /^Ignored[^:]*:\s*(.*)$/s.exec(summary.trim());
  return (m ? m[1]! : summary).replace(/\.$/, '');
}

export function checkManifest(parsed: ParsedManifest, ref: Reference, folder: FolderListing | undefined): Finding[] {
  const findings: Finding[] = [];
  const add = (at: { start: number; end: number }, severity: Finding['severity'], code: string, message: string, unnecessary = false) =>
    findings.push({ start: at.start, end: at.end, severity, code, message, unnecessary });

  const entries: Record<string, { value: string; at: { start: number; end: number } }[]> = {};
  let page: { value: string; at: { start: number; end: number } } | undefined;
  let legacy: boolean | undefined;
  let firstClient: { value: string; at: { start: number; end: number } } | undefined;
  let sites = 0;
  let sitesAt: { start: number; end: number } | undefined;
  const listNames = Object.entries(LISTS).flatMap(([plural, singular]) => [plural, singular]);

  for (const call of parsed.calls) {
    const keyAt = { start: call.keyStart, end: call.keyEnd };
    const known = ref.manifestKeys.get(call.key);
    if (!known) {
      const guess = near(call.key, listNames);
      add(keyAt, 'warning', 'unknown-key', guess ? `unknown key \`${call.key}\` (did you mean \`${guess}\`?); ignored` : `unknown key \`${call.key}\`; ignored`);
      continue;
    }
    if (known.status === 'ignored-with-note') {
      add(keyAt, 'warning', 'ignored-key', `\`${call.key}\` is ignored: ${ignoredReason(known.summary)}`, true);
      continue;
    }
    if (known.status === 'ignored') continue;
    const name = canonical(ref, call.key)!;
    if (name in LISTS) checkList(call, name, entries, add);
    else if (name === 'legacy_client_scripts') {
      const value = call.values[0];
      const word = value?.strings[0]?.value ?? value?.others[0]?.value;
      if (value && call.values.length === 1 && value.kind !== 'list' && ['yes', 'true', 'no', 'false'].includes(word ?? '')) {
        legacy = word === 'yes' || word === 'true';
      } else {
        add(value ?? keyAt, 'error', 'legacy-value', "`legacy_client_scripts` takes 'yes' or 'no'");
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
  const client = entries.client_scripts ?? [];
  firstClient = client[0];
  if (firstClient && legacy !== true) {
    add(firstClient.at, 'error', 'client-scripts',
      `\`client_scripts\` lists \`${firstClient.value}\`, but ROME VI resources have no client scripts: a resource runs on the server, which tells each player's game what to do (game natives with \`InvokeNative(player, ...)\`, pages with \`SendNUIMessage(player, ...)\`, what must run every frame with in-game functions). Move the script's work to a server script (docs/PORTING.md shows how). To run it in players' games as FiveM does meanwhile, add \`legacy_client_scripts 'yes'\` to the manifest (compatibility mode)`);
  }
  if (sites > 0 && !page && sitesAt) add(sitesAt, 'warning', 'ui-sites', '`ui_sites` does nothing without `ui_page`; ignored', true);

  // `files` entries: patterns and page files only with a page.
  for (const file of entries.files ?? []) {
    const pageWhy = checkPageFile(file.value);
    if (pageWhy) {
      add(file.at, 'error', 'path', pageWhy);
      continue;
    }
    if (!page) {
      const why = checkScriptPath(file.value);
      if (why) add(file.at, 'error', 'path', `in \`files\`, ${why}`);
    }
  }

  const server = new Set((entries.server_scripts ?? []).map((e) => e.value));
  for (const [list, items] of Object.entries(entries)) {
    for (const item of items) {
      if (item.value === 'manifest.lua' && list !== 'dependencies') {
        add(item.at, 'error', 'manifest-listed', `\`${list}\` lists manifest.lua; leave it out: the server makes the players' copy itself`);
      } else if (list !== 'server_scripts' && list !== 'dependencies' && server.has(item.value)) {
        add(item.at, 'error', 'server-file-shared', `${item.value} is a server script and also listed for players to download; server scripts are never sent to players, so list it in one place only`);
      }
    }
  }

  const count = ['client_scripts', 'server_scripts', 'shared_scripts', 'files'].reduce((n, l) => n + (entries[l]?.length ?? 0), 0);
  if (count > 63) {
    const first = parsed.calls[0];
    add(first ? { start: first.keyStart, end: first.keyEnd } : { start: 0, end: 0 }, 'error', 'too-many-files',
      `it lists ${count} files; a resource has at most 63 (the manifest is the 64th)`);
  }

  if (folder) {
    for (const list of ['client_scripts', 'server_scripts', 'shared_scripts', 'files']) {
      for (const item of entries[list] ?? []) {
        if (item.value === 'manifest.lua') continue;
        if (list === 'files' && isGlob(item.value)) {
          if (page && !folder.files.some((f) => globMatch(item.value, f))) {
            add(item.at, 'error', 'missing-file', `in \`files\`, \`${item.value}\` matches no file of the resource; the page would miss it`);
          }
          continue;
        }
        missing(folder, list, item, add);
      }
    }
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

type Add = (at: { start: number; end: number }, severity: Finding['severity'], code: string, message: string, unnecessary?: boolean) => void;

function missing(folder: FolderListing, list: string, item: { value: string; at: { start: number; end: number } }, add: Add): void {
  const found = lookup(folder, item.value);
  if (!found) {
    add(item.at, 'error', 'missing-file', `\`${list}\` names ${item.value}, which does not exist in the resource's folder`);
  } else if (found !== 'exact') {
    add(item.at, 'warning', 'file-case', `\`${list}\` names ${item.value}, but the file is ${found.other}: on Linux servers the names must match exactly`);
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
      add(value, 'error', 'list-value', `\`${singular}\` takes a quoted name ('${list === 'dependencies' ? 'other' : 'file.lua'}') or a list ({ 'a', 'b' }), not ${what}`);
    }
    if (value.strings.length > 64) {
      add(value, 'error', 'list-size', `\`${list}\` lists ${value.strings.length} entries at once; at most 64`);
    }
    for (const s of value.strings) {
      const at = { start: s.start, end: s.end };
      if (list === 'dependencies') {
        if (s.value.startsWith('/')) {
          add(at, 'information', 'fivem-requirement', `dependency \`${s.value}\` is a FiveM server requirement; ignored`, true);
          continue;
        }
        const why = checkResourceName(s.value);
        if (why) add(at, 'error', 'name', `in \`dependencies\`, ${why}`);
      } else if (SCRIPT_LISTS.has(list)) {
        const why = checkScriptPath(s.value);
        if (why) add(at, 'error', 'path', `in \`${list}\`, ${why}`);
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
  return out;
}
