// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Extension-host tests: the extension in a real VS Code, on the folder run.ts makes.
import assert from 'node:assert/strict';
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';

const server = process.env.ROMEVI_TEST_SERVER!;

/** The hud example's manifest, whichever name it has. */
const hudManifest = `resources/[examples]/hud-demo/${fs.existsSync(path.join(server, 'resources/[examples]/hud-demo/manifest.pluto')) ? 'manifest.pluto' : 'manifest.lua'}`;

async function until<T>(what: string, fn: () => T | undefined | Promise<T | undefined>, ms = 20000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const value = await fn();
    if (value) return value;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

async function open(file: string): Promise<vscode.TextDocument> {
  const doc = await vscode.workspace.openTextDocument(path.join(server, file));
  await vscode.window.showTextDocument(doc);
  return doc;
}

const diagnostics = (doc: vscode.TextDocument) => vscode.languages.getDiagnostics(doc.uri).filter((d) => d.source === 'ROME VI');

const tests: [string, () => Promise<void>][] = [
  ['the extension activates', async () => {
    const ext = vscode.extensions.all.find((e) => e.packageJSON.name === 'romevi');
    assert.ok(ext, 'the extension is loaded');
    await ext.activate();
    assert.ok(ext.isActive);
  }],
  ['a broken manifest gets the server\'s errors', async () => {
    const doc = await open('resources/broken/manifest.lua');
    const found = await until('manifest diagnostics', () => (diagnostics(doc).length >= 2 ? diagnostics(doc) : undefined));
    const messages = found.map((d) => d.message).join('\n');
    assert.match(messages, /missing\.lua, which does not exist/);
    assert.match(messages, /'client_script' is gone/);
  }],
  ['the examples\' manifests have no problems', async () => {
    const doc = await open(hudManifest);
    await new Promise((r) => setTimeout(r, 1000));
    assert.deepEqual(diagnostics(doc).map((d) => d.message), []);
  }],
  ['a .pluto file is language lua, and Pluto\'s own parser checks it', async () => {
    const doc = await open('resources/pluto-demo/server.pluto');
    assert.equal(doc.languageId, 'lua');
    const found = await until('Pluto diagnostics', () => {
      const list = vscode.languages.getDiagnostics(doc.uri).filter((d) => d.source?.startsWith('ROME VI (Pluto'));
      return list.length ? list : undefined;
    });
    assert.equal(found[0]!.range.start.line, 2);
    assert.match(found[0]!.message, /unexpected symbol/);
  }],
  ['manifest.pluto is checked as a manifest', async () => {
    const doc = await open('resources/pluto-demo/manifest.pluto');
    assert.equal(doc.languageId, 'lua');
    const editor = vscode.window.activeTextEditor!;
    await editor.edit((e) => e.insert(new vscode.Position(0, 0), "scirpts 'x'\n"));
    const found = await until('manifest diagnostics', () => (diagnostics(doc).length ? diagnostics(doc) : undefined));
    assert.match(found[0]!.message, /did you mean 'scripts'/);
    await vscode.commands.executeCommand('workbench.action.revertAndCloseActiveEditor');
  }],
  ['manifest keys complete, with docs', async () => {
    const doc = await open(hudManifest);
    const end = doc.lineAt(doc.lineCount - 1).range.end;
    const editor = vscode.window.activeTextEditor!;
    await editor.edit((e) => e.insert(end, '\nui_s'));
    const at = doc.lineAt(doc.lineCount - 1).range.end;
    const list = await vscode.commands.executeCommand<vscode.CompletionList>('vscode.executeCompletionItemProvider', doc.uri, at);
    const labels = list.items.map((i) => (typeof i.label === 'string' ? i.label : i.label.label));
    assert.ok(labels.includes('ui_sites'), labels.slice(0, 20).join(', '));
    await vscode.commands.executeCommand('workbench.action.revertAndCloseActiveEditor');
  }],
  ['server.toml: what its lists name is looked for, and completes', async () => {
    const doc = await open('server.toml');
    assert.equal(doc.languageId, 'toml');
    const found = await until('server.toml diagnostics', () => (diagnostics(doc).length >= 2 ? diagnostics(doc) : undefined));
    const messages = found.map((d) => d.message).join('\n');
    assert.match(messages, /there is no file `gone\.toml`/);
    assert.match(messages, /no resource called `nope`/);
    assert.doesNotMatch(messages, /\[examples\]/);
    const at = doc.positionAt(doc.getText().indexOf('nope') + 1);
    const list = await vscode.commands.executeCommand<vscode.CompletionList>('vscode.executeCompletionItemProvider', doc.uri, at);
    const labels = list.items.map((i) => (typeof i.label === 'string' ? i.label : i.label.label));
    assert.ok(labels.includes('hud-demo') && labels.includes('[examples]'), labels.slice(0, 20).join(', '));
  }],
  ['in-game function bodies complete the game\'s globals', async () => {
    const doc = await vscode.workspace.openTextDocument({ language: 'lua', content: 'local F = InGameFunction(function()\n  Se\nend)' });
    const list = await vscode.commands.executeCommand<vscode.CompletionList>('vscode.executeCompletionItemProvider', doc.uri, new vscode.Position(1, 4));
    const labels = new Set(list.items.map((i) => (typeof i.label === 'string' ? i.label : i.label.label)));
    assert.ok(labels.has('Server'));
    assert.ok(labels.has('Native'));
    assert.ok(!labels.has('Command'));
  }],
];

export async function run(): Promise<void> {
  const failures: string[] = [];
  for (const [name, fn] of tests) {
    try {
      await fn();
      console.log(`  ok  ${name}`);
    } catch (error) {
      console.log(`  FAIL  ${name}\n${(error as Error).stack}`);
      failures.push(name);
    }
  }
  if (failures.length) throw new Error(`${failures.length} of ${tests.length} extension-host tests failed: ${failures.join('; ')}`);
  console.log(`${tests.length} extension-host tests passed`);
}
