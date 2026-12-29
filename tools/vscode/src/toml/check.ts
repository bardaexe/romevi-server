// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// What no schema can say of a server's .toml file: whether the resources, categories and files
// it names are there.
import { Finding } from '../findings';
import { ResourceIndex } from '../folders';
import { checkResourceName, isCategory, near } from '../rules';
import { Entry, ServerLists } from './scan';

export interface TomlContext {
  /** The server's resources, when its `resources` folder was found. */
  resources?: ResourceIndex;
  /** Whether a file exists, relative to the server's folder. */
  exists?: (relative: string) => boolean;
}

/** The file the server reads by itself. */
const SECRETS_FILE = 'secrets.toml';

export function checkLists(lists: ServerLists, context: TomlContext): Finding[] {
  const findings: Finding[] = [];
  const add = (at: Entry, severity: Finding['severity'], code: string, message: string) =>
    findings.push({ start: at.start, end: at.end, severity, code, message });

  for (const file of lists.include?.entries ?? []) {
    if (file.value === SECRETS_FILE) {
      add(file, 'error', 'include-secrets', `${SECRETS_FILE} is read by itself when it is there; take it out of include`);
    } else if (!file.value.endsWith('.toml')) {
      add(file, 'error', 'include-kind', `\`${file.value}\` is not a .toml file`);
    } else if (context.exists && !context.exists(file.value)) {
      add(file, 'error', 'missing-file', `there is no file \`${file.value}\` in the server's folder`);
    }
  }

  for (const file of lists.modFiles) {
    if (file.value && context.exists && !context.exists(file.value)) {
      add(file, 'error', 'missing-file', `there is no \`${file.value}\` in the server's folder`);
    }
  }

  const seen = new Set<string>();
  for (const entry of lists.start?.entries ?? []) {
    const name = entry.value;
    if (seen.has(name)) add(entry, 'information', 'listed-twice', `\`${name}\` is listed already: its first place counts`);
    seen.add(name);
    if (isCategory(name)) {
      if (context.resources && !context.resources.categories.has(name)) {
        add(entry, 'error', 'unknown-category', `there is no category folder called \`${name}\` in resources (categories are folders whose name is in brackets, such as resources/[core])`);
      }
      continue;
    }
    const why = checkResourceName(name);
    if (why) {
      add(entry, 'error', 'name', `start lists resources (their folders' names) and "[category]" folders: ${why}`);
      continue;
    }
    if (!context.resources) continue;
    const folders = context.resources.resources.get(name);
    if (!folders) {
      const guess = near(name, context.resources.resources.keys());
      add(entry, 'warning', 'unknown-resource', `there is no resource called \`${name}\` in resources${guess ? ` (did you mean \`${guess}\`?)` : ''}`);
    } else if (folders.length > 1) {
      add(entry, 'error', 'duplicate-resource', `the name \`${name}\` is taken by ${folders.length} folders (${folders.join(' and ')}); neither can load until one is renamed`);
    }
  }
  return findings;
}
