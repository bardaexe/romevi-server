// The reference's entries as Markdown for hovers and completion items.
import { ApiCommand, ApiFunction, ApiSetting, ManifestKey } from './api';
import { settingChoices, settingRange } from './cfg/check';

export interface DocUrls {
  /** `{name}`: a native's name. */
  native: string;
  /** `{kind}` and `{name}`: an entry of the reference (`function`, `SpawnPlayer`). */
  reference: string;
}

export const DEFAULT_URLS: DocUrls = {
  native: 'https://portal.romevi.net/docs/natives/{name}',
  reference: 'https://portal.romevi.net/docs/reference/{kind}/{name}',
};

/** The page of a reference id (`ref:function/SpawnPlayer`). */
export function referenceUrl(urls: DocUrls, id: string): string | undefined {
  const m = /^ref:([a-z]+)\/(.+)$/.exec(id);
  if (!m) return undefined;
  if (m[1] === 'native') return urls.native.replace(/\{name\}|<NAME>/g, encodeURIComponent(m[2]!));
  return urls.reference.replace('{kind}', m[1]!).replace('{name}', encodeURIComponent(m[2]!));
}

function text(s: string): string {
  return s.replace(/\r\n/g, '\n').trim();
}

/** `(ref:function/X)` links and bare `ref:` ids as links to the reference. */
function links(s: string, urls: DocUrls): string {
  return text(s)
    .replace(/\]\((ref:[a-z]+\/[^)\s]+)\)/g, (_all, id: string) => `](${referenceUrl(urls, id) ?? id})`)
    .replace(/(^|[\s,(])(ref:[a-z]+\/[A-Za-z0-9_.:\-<>]+)/g, (_all, pre: string, id: string) => {
      const url = referenceUrl(urls, id);
      return url ? `${pre}[${id.slice(id.indexOf('/') + 1)}](${url})` : `${pre}${id}`;
    });
}

function see(ids: string[], urls: DocUrls): string {
  if (!ids.length) return '';
  return 'See: ' + ids.map((id) => {
    const url = referenceUrl(urls, id);
    const name = id.slice(id.indexOf('/') + 1);
    return url ? `[${name}](${url})` : name;
  }).join(', ');
}

export function functionSignature(fn: ApiFunction): string {
  if (fn.kind === 'variable') return `${fn.name}: ${fn.type ?? 'any'}`;
  if (fn.kind === 'table') return `${fn.name}: table`;
  const params = fn.params.map((p) => `${p.name}${p.optional ? '?' : ''}: ${p.type}`).join(', ');
  const returns = fn.returns.map((r) => r.type).join(', ');
  return `function ${fn.name}(${params})${returns ? `: ${returns}` : ''}`;
}

export function functionMarkdown(fn: ApiFunction, urls: DocUrls): string {
  const parts = ['```lua\n' + functionSignature(fn) + '\n```', links(fn.summary, urls)];
  if (fn.description) parts.push(links(fn.description, urls));
  const params = fn.params.filter((p) => p.doc).map((p) => `- \`${p.name}\`: ${text(p.doc)}`);
  if (params.length) parts.push(params.join('\n'));
  for (const example of fn.examples.slice(0, 1)) {
    parts.push(`**${example.title}**\n\n\`\`\`lua\n${text(example.lua)}\n\`\`\``);
  }
  const more = [see(fn.see, urls), `[Reference](${referenceUrl(urls, fn.id)})`].filter(Boolean).join(' · ');
  parts.push(more);
  return parts.join('\n\n');
}

export function commandMarkdown(command: ApiCommand, urls: DocUrls): string {
  const parts = ['```romevi-cfg\n' + command.usage + '\n```', links(command.summary, urls)];
  if (command.description) parts.push(links(command.description, urls));
  const params = command.params
    .filter((p) => p.doc || p.choices.length)
    .map((p) => `- \`${p.name}\`${p.optional ? ' (optional)' : ''}: ${text(p.doc)}${p.choices.length ? ` (${p.choices.join(', ')})` : ''}`);
  if (params.length) parts.push(params.join('\n'));
  const facts: string[] = [];
  if (command.default !== null) facts.push(`Default: \`${command.default}\``);
  facts.push(command.live ? 'Changes take effect while the server runs' : 'Read when the server starts');
  if (command.console) facts.push(`Console: \`${command.console}\``);
  if (command.ace) facts.push(`ACE: \`${command.ace}\``);
  if (command.status !== 'active') facts.push(`Status: ${command.status}`);
  parts.push(facts.join(' · '));
  if (command.example) parts.push('```romevi-cfg\n' + command.example + '\n```');
  const more = [see(command.see, urls), `[Reference](${referenceUrl(urls, command.id)})`].filter(Boolean).join(' · ');
  parts.push(more);
  return parts.join('\n\n');
}

export function settingMarkdown(setting: ApiSetting, urls: DocUrls): string {
  const parts = ['```romevi-cfg\nset ' + setting.name + ' <' + setting.type + '>\n```', links(setting.summary, urls)];
  if (setting.description) parts.push(links(setting.description, urls));
  const facts: string[] = [`Takes: ${setting.takes}`];
  const range = settingRange(setting);
  if (range) facts.push(`Range: ${range.min} to ${range.max}${range.unit ? ` ${range.unit}` : ''}`);
  const choices = settingChoices(setting);
  if (choices.length && setting.type !== 'switch') facts.push(`One of: ${choices.join(', ')}`);
  if (setting.default !== null) facts.push(`Default: \`${setting.default}\``);
  facts.push(setting.live ? 'Changes take effect while the server runs' : 'Read when the server starts');
  if (setting.convar) facts.push('Resources read it with `GetConvar`');
  if (setting.status !== 'active') facts.push(`Status: ${setting.status}`);
  parts.push(facts.join(' · '));
  parts.push('```romevi-cfg\n' + setting.example + '\n```');
  const more = [see(setting.see, urls), `[Reference](${referenceUrl(urls, setting.id)})`].filter(Boolean).join(' · ');
  parts.push(more);
  return parts.join('\n\n');
}

export function manifestKeyMarkdown(key: ManifestKey, urls: DocUrls): string {
  const status =
    key.status === 'read' ? '' : key.status === 'ignored' ? 'A FiveM key: ignored here.' : 'A FiveM key: ignored, with a warning.';
  const parts = [`**${key.name}**${key.aliases.length ? ` (also \`${key.aliases.join('`, `')}\`)` : ''}`, links(key.summary, urls)];
  if (key.description) parts.push(links(key.description, urls));
  const facts = [`Takes: ${key.takes}`, status].filter(Boolean);
  parts.push(facts.join(' · '));
  if (key.example) parts.push('```lua\n' + text(key.example) + '\n```');
  const more = [see(key.see, urls), `[Reference](${referenceUrl(urls, key.id)})`].filter(Boolean).join(' · ');
  parts.push(more);
  return parts.join('\n\n');
}
