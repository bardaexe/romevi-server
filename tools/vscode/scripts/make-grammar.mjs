// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// Writes syntaxes/romevi-cfg.tmLanguage.json: the server.cfg grammar, whose command names come
// from data/api/romevi-api.json. `npm run sync` runs it after copying the data.
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const api = JSON.parse(readFileSync(join(root, 'data', 'api', 'romevi-api.json'), 'utf8'));
const cfg = api.commands.filter((c) => c.contexts.includes('server.cfg')).map((c) => c.name).sort();
const special = ['set', 'sets', 'ensure', 'start'];

const grammar = {
  $schema: 'https://raw.githubusercontent.com/martinring/tmlanguage/master/tmlanguage.json',
  name: 'ROME VI server.cfg',
  scopeName: 'source.romevi-cfg',
  patterns: [{ include: '#comment' }, { include: '#line' }],
  repository: {
    comment: {
      patterns: [
        { name: 'comment.line.number-sign.romevi-cfg', match: '#.*$' },
        { name: 'comment.line.double-slash.romevi-cfg', match: '//.*$' },
      ],
    },
    line: {
      patterns: [
        {
          begin: '^\\s*(set|sets)\\b(?:\\s+([^\\s#"\']+))?',
          beginCaptures: { 1: { name: 'keyword.control.romevi-cfg' }, 2: { name: 'variable.other.setting.romevi-cfg' } },
          end: '$',
          patterns: [{ include: '#comment' }, { include: '#value' }],
        },
        {
          begin: '^\\s*(ensure|start)\\b',
          beginCaptures: { 1: { name: 'keyword.control.romevi-cfg' } },
          end: '$',
          patterns: [
            { include: '#comment' },
            { name: 'entity.name.namespace.category.romevi-cfg', match: '\\[[^\\]\\s]*\\]' },
            { name: 'entity.name.type.resource.romevi-cfg', match: '[A-Za-z0-9_\\-]+' },
            { include: '#value' },
          ],
        },
        {
          begin: `^\\s*(${cfg.filter((n) => !special.includes(n)).join('|')})\\b`,
          beginCaptures: { 1: { name: 'keyword.control.romevi-cfg' } },
          end: '$',
          patterns: [
            { include: '#comment' },
            { name: 'constant.language.romevi-cfg', match: '\\b(allow|deny)\\b' },
            { name: 'support.class.principal.romevi-cfg', match: '\\b(group|identifier|resource|player|builtin)\\.[^\\s#]+' },
            { include: '#value' },
          ],
        },
        {
          // A word the server does not take as a line.
          begin: '^\\s*([^\\s#/]+)',
          beginCaptures: { 1: { name: 'invalid.illegal.unknown-command.romevi-cfg' } },
          end: '$',
          patterns: [{ include: '#comment' }, { include: '#value' }],
        },
      ],
    },
    value: {
      patterns: [
        { name: 'string.quoted.double.romevi-cfg', begin: '"', end: '"|$', patterns: [{ name: 'constant.character.escape.romevi-cfg', match: '\\\\["\\\\]' }] },
        { name: 'string.quoted.single.romevi-cfg', begin: "'", end: "'|$", patterns: [{ name: 'constant.character.escape.romevi-cfg', match: "\\\\['\\\\]" }] },
        { name: 'constant.numeric.romevi-cfg', match: '(?<![\\w.])-?[0-9]+(\\.[0-9]+)?(:[0-9]+)?(?![\\w.])' },
        { name: 'constant.language.romevi-cfg', match: '\\b(on|off|true|false|yes|no)\\b' },
        { name: 'invalid.illegal.semicolon.romevi-cfg', match: ';' },
      ],
    },
  },
};
writeFileSync(join(root, 'syntaxes', 'romevi-cfg.tmLanguage.json'), JSON.stringify(grammar, null, 2) + '\n');
console.log(`wrote the server.cfg grammar (${cfg.length} commands)`);
