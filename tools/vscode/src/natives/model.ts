// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// How a native is shown: its signature, a badge for how its name is known, and its docs.
import { Native } from '../api';

/** The confidence words that mean the name is known for sure (natives' fully documented rule). */
const STRONG = new Set(['traced', 'corroborated', 'verified-high', 'verified-medium']);

/** Why a resource's call of a refused native never runs, by `refused`. */
const REFUSED: Record<NonNullable<Native['refused']>, string> = {
  crash: 'Never runs: calling it crashes the game, so the server refuses it.',
  framework: 'Never runs from a resource: only ROME VI\'s framework calls it, because a resource cannot give it a safe argument.',
  unnamed: 'Never runs: it has no name yet.',
};

/** A short badge: how sure the name is, and whether it runs. */
export function badge(native: Native): string {
  if (native.refused === 'crash') return 'refused: crashes the game';
  if (native.refused === 'framework') return 'refused: framework only';
  if (native.refused === 'unnamed') return 'refused: unnamed';
  const sure = STRONG.has(native.confidence) ? 'name sure' : 'name guessed';
  const docs = native.fully_documented ? ', fully documented' : '';
  return `${native.confidence} (${sure}${docs})`;
}

/** `GET_ENTITY_HEALTH(entity: Entity): int` */
export function signature(native: Native, name = native.name): string {
  const params = native.params.map((p) => `${p.name}: ${p.type}`).join(', ');
  return `${name}(${params}): ${native.returns}`;
}

/** The page of a native's documentation, from the URL pattern setting. */
export function docsUrl(pattern: string, native: Native | string): string {
  const name = typeof native === 'string' ? native : native.name;
  return pattern.replace(/\{name\}|<NAME>/g, encodeURIComponent(name));
}

/** A native's documentation, in Markdown. */
export function nativeMarkdown(native: Native, urlPattern: string, options: { examples?: boolean } = {}): string {
  const parts: string[] = [];
  parts.push('```lua\n' + signature(native) + '\n```');
  const names = native.aliases.filter((n) => n !== native.name);
  parts.push(
    [
      `**${native.namespace}** \`${native.hash}\``,
      `Name: ${badge(native)}`,
      names.length ? `Also: ${names.map((n) => `\`${n}\``).join(', ')}` : '',
    ]
      .filter(Boolean)
      .join(' · '),
  );
  if (native.refused) {
    parts.push(REFUSED[native.refused]);
  }
  if (options.examples !== false) {
    for (const example of native.examples.slice(0, 2)) {
      parts.push(`**${example.title}**\n\n\`\`\`lua\n${example.lua.replace(/\r\n/g, '\n').trimEnd()}\n\`\`\``);
    }
  }
  parts.push(`[Open the docs for ${native.name}](${docsUrl(urlPattern, native)})`);
  return parts.join('\n\n');
}
