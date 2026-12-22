// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The bundled Pluto grammar: the pinned files are upstream's, the patches apply, and every form
// of Pluto the samples show is highlighted.
import assert from 'node:assert/strict';
import { createHash } from 'crypto';
import * as fs from 'fs';
import * as path from 'path';
import { test } from 'node:test';
import * as onig from 'vscode-oniguruma';
import { IGrammar, INITIAL, Registry, parseRawGrammar } from 'vscode-textmate';
import plutoTokens from '../../data/pluto-tokens.json';
import { PINNED, applyPatch, patchFiles, patchedGrammar } from '../../scripts/grammar.mjs';
import { indentationPatterns } from '../../src/pluto/indentation';
import { EXT, exampleResources, scriptPath } from './helpers';

const FIXTURES = path.join(EXT, 'test', 'fixtures', 'pluto');
/** Upstream's files at the pinned commit (syntaxes/pluto/UPSTREAM.md has the same hashes). */
const PINNED_HASHES: Record<string, string> = {
  'syntaxes/pluto/Pluto.tmLanguage': 'e10a91cd2d2fee49517b46cf15c0a8062077affe15ca668478cb6d2502df7ade',
  'syntaxes/pluto/language-config.json': 'b14515bc3d3e05e4bac07ab5ef3ec379147295eecebed7d045f3d8a4d70f5bc0',
  'syntaxes/pluto/LICENSE': '71af3149ab5d9e953cfd9c7ac4a77459b094aa70907b364436d2dc37cafa3ae0',
  'test/fixtures/pluto/visual-check.pluto': '240a71e874c1a77ba5df7c9ab656eb333336385ad60445331c48d2086e6279a6',
};

let loading: Promise<IGrammar> | undefined;
function grammar(): Promise<IGrammar> {
  loading ??= (async () => {
    const wasm = fs.readFileSync(path.join(EXT, 'node_modules', 'vscode-oniguruma', 'release', 'onig.wasm'));
    await onig.loadWASM(new Uint8Array(wasm).buffer);
    const registry = new Registry({
      onigLib: Promise.resolve({
        createOnigScanner: (sources: string[]) => new onig.OnigScanner(sources),
        createOnigString: (text: string) => new onig.OnigString(text),
      }),
      loadGrammar: async (scope) => (scope === 'source.pluto' ? parseRawGrammar(patchedGrammar()) : null),
    });
    return (await registry.loadGrammar('source.pluto'))!;
  })();
  return loading;
}

interface Scoped {
  line: number;
  text: string;
  scopes: string[];
}

async function scoped(text: string): Promise<Scoped[]> {
  const pluto = await grammar();
  const out: Scoped[] = [];
  let stack = INITIAL;
  text.split(/\r?\n/).forEach((source, line) => {
    const result = pluto.tokenizeLine(source, stack);
    stack = result.ruleStack;
    for (const token of result.tokens) out.push({ line: line + 1, text: source.slice(token.startIndex, token.endIndex), scopes: token.scopes });
  });
  return out;
}

const invalid = (tokens: Scoped[]) => tokens.filter((t) => t.scopes.some((s) => s.startsWith('invalid.'))).map((t) => `${t.line}: ${t.text}`);

test('the pinned files are upstream\'s, byte for byte', () => {
  const upstream = fs.readFileSync(path.join(EXT, 'syntaxes', 'pluto', 'UPSTREAM.md'), 'utf8');
  for (const [file, hash] of Object.entries(PINNED_HASHES)) {
    assert.equal(createHash('sha256').update(fs.readFileSync(path.join(EXT, file))).digest('hex'), hash, file);
    assert.ok(upstream.includes(hash), `UPSTREAM.md names the hash of ${file}`);
  }
});

test('the patches apply cleanly, and each is listed', () => {
  const upstream = fs.readFileSync(path.join(EXT, 'syntaxes', 'pluto', 'UPSTREAM.md'), 'utf8');
  for (const file of patchFiles()) assert.ok(upstream.includes(file), `UPSTREAM.md lists ${file}`);
  const built = patchedGrammar();
  if (!patchFiles().length) assert.equal(built, fs.readFileSync(PINNED, 'utf8'));
  const patch = '--- a\n+++ b\n@@ -1,3 +1,4 @@\n one\n-two\n+2\n+2b\n three\n@@ -5,1 +6,1 @@\n-five\n+5\n';
  assert.equal(applyPatch('one\ntwo\nthree\nfour\nfive\n', patch), 'one\n2\n2b\nthree\nfour\n5\n');
  assert.throws(() => applyPatch('one\nother\nthree\nfour\nfive\n', patch), /does not apply/);
});

test('upstream\'s check file, our samples and a plain script have nothing invalid', async () => {
  for (const file of ['visual-check.pluto', 'samples.pluto']) {
    assert.deepEqual(invalid(await scoped(fs.readFileSync(path.join(FIXTURES, file), 'utf8'))), [], file);
  }
  const script = scriptPath(exampleResources().find((d) => path.basename(d) === 'hud-demo')!, 'server');
  assert.deepEqual(invalid(await scoped(fs.readFileSync(script, 'utf8'))), [], script);
});

/** The tokens in a row that spell `word`, or none. */
function partsOf(tokens: Scoped[], word: string): Scoped[] {
  for (let i = 0; i < tokens.length; i++) {
    let text = '';
    for (let j = i; j < tokens.length && word.startsWith(text); j++) {
      text += tokens[j]!.text;
      if (text === word) return tokens.slice(i, j + 1);
    }
  }
  return [];
}

test('the samples show every keyword and operator of Pluto, each with a scope of its own', async () => {
  const tokens = await scoped(fs.readFileSync(path.join(FIXTURES, 'samples.pluto'), 'utf8'));
  const bare: string[] = [];
  const code = tokens.filter((t) => !t.scopes.some((s) => s.startsWith('comment') || s.startsWith('string')));
  for (const word of [...plutoTokens.keywords, ...plutoTokens.operators]) {
    const isWord = /^\w+$/.test(word);
    const found = code.filter((t) => (isWord ? t.text.trim() === word : t.text.includes(word)));
    // An operator the grammar splits (`/`, `/`, `=`): its parts.
    const seen = found.length || isWord ? found : partsOf(code, word);
    if (!seen.length || seen.some((t) => t.scopes.length < 2)) bare.push(word);
  }
  assert.deepEqual(bare, []);
});

test('Pluto\'s indentation rules indent its blocks', () => {
  const patterns = indentationPatterns(fs.readFileSync(path.join(EXT, 'syntaxes', 'pluto', 'language-config.json'), 'utf8'));
  const increase = new RegExp(patterns.increaseIndentPattern);
  const decrease = new RegExp(patterns.decreaseIndentPattern);
  for (const line of ['class Point', 'enum Color begin', 'switch x do', 'if x then', 'local function f()']) assert.ok(increase.test(line), line);
  assert.ok(!increase.test('local entry'));
  assert.ok(decrease.test('end') && decrease.test('else'));
});
