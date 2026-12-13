// Extension-host tests: the extension in a real VS Code, on the folder run.ts makes.
import assert from 'node:assert/strict';
import * as path from 'path';
import * as vscode from 'vscode';

const server = process.env.ROMEVI_TEST_SERVER!;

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
    assert.match(messages, /legacy_client_scripts 'yes'/);
  }],
  ['the examples\' manifests have no problems', async () => {
    const doc = await open('resources/[examples]/hud-demo/manifest.lua');
    await new Promise((r) => setTimeout(r, 1000));
    assert.deepEqual(diagnostics(doc).map((d) => d.message), []);
  }],
  ['manifest keys complete, with docs', async () => {
    const doc = await open('resources/[examples]/hud-demo/manifest.lua');
    const end = doc.lineAt(doc.lineCount - 1).range.end;
    const editor = vscode.window.activeTextEditor!;
    await editor.edit((e) => e.insert(end, '\nui_s'));
    const at = doc.lineAt(doc.lineCount - 1).range.end;
    const list = await vscode.commands.executeCommand<vscode.CompletionList>('vscode.executeCompletionItemProvider', doc.uri, at);
    const labels = list.items.map((i) => (typeof i.label === 'string' ? i.label : i.label.label));
    assert.ok(labels.includes('ui_sites'), labels.slice(0, 20).join(', '));
    await vscode.commands.executeCommand('workbench.action.revertAndCloseActiveEditor');
  }],
  ['server.cfg is its own language, checked from the reference', async () => {
    const doc = await open('server.cfg');
    await until('the cfg language', () => (doc.languageId === 'romevi-cfg' ? true : undefined));
    const reopened = vscode.workspace.textDocuments.find((d) => d.uri.toString() === doc.uri.toString())!;
    const found = await until('cfg diagnostics', () => (diagnostics(reopened).length >= 2 ? diagnostics(reopened) : undefined));
    const messages = found.map((d) => d.message).join('\n');
    assert.match(messages, /sv_maxclients must be 2 to 128/);
    assert.match(messages, /no resource called `nope`/);
    assert.doesNotMatch(messages, /\[examples\]/);
    const hover = await vscode.commands.executeCommand<vscode.Hover[]>('vscode.executeHoverProvider', reopened.uri, new vscode.Position(1, 3));
    const text = hover.flatMap((h) => h.contents.map((c) => (typeof c === 'string' ? c : c.value))).join('\n');
    assert.match(text, /Player slots/);
  }],
  ['another .cfg in the server folder is detected', async () => {
    const doc = await open('extra.cfg');
    await until('the cfg language', () => (vscode.workspace.textDocuments.find((d) => d.uri.toString() === doc.uri.toString())?.languageId === 'romevi-cfg' ? true : undefined));
    const reopened = vscode.workspace.textDocuments.find((d) => d.uri.toString() === doc.uri.toString())!;
    const found = await until('cfg diagnostics', () => (diagnostics(reopened).length ? diagnostics(reopened) : undefined));
    assert.match(found[0]!.message, /population_crowd must be 0 to 1.5/);
  }],
  ['native names complete inside InvokeNative strings, and hover', async () => {
    const doc = await vscode.workspace.openTextDocument({ language: 'lua', content: "InvokeNative(player, 'GET_ENTITY_HEA')" });
    await vscode.window.showTextDocument(doc);
    const list = await vscode.commands.executeCommand<vscode.CompletionList>('vscode.executeCompletionItemProvider', doc.uri, new vscode.Position(0, 35));
    const labels = list.items.map((i) => (typeof i.label === 'string' ? i.label : i.label.label));
    assert.ok(labels.includes('GET_ENTITY_HEALTH'));
    const doc2 = await vscode.workspace.openTextDocument({ language: 'lua', content: "InvokeNative(player, 'GET_ENTITY_HEALTH', ped)" });
    const hover = await vscode.commands.executeCommand<vscode.Hover[]>('vscode.executeHoverProvider', doc2.uri, new vscode.Position(0, 25));
    const text = hover.flatMap((h) => h.contents.map((c) => (typeof c === 'string' ? c : c.value))).join('\n');
    assert.match(text, /GET_ENTITY_HEALTH\(entity: Entity\): int/);
    assert.match(text, /portal\.romevi\.net\/docs\/natives\/GET_ENTITY_HEALTH/);
    const help = await vscode.commands.executeCommand<vscode.SignatureHelp>('vscode.executeSignatureHelpProvider', doc2.uri, new vscode.Position(0, 44));
    assert.match(help.signatures[0]!.label, /entity: Entity/);
  }],
  ['in-game function bodies complete the game\'s globals and natives', async () => {
    const doc = await vscode.workspace.openTextDocument({ language: 'lua', content: 'local F = InGameFunction(function()\n  PLAYER_PE\nend)' });
    const list = await vscode.commands.executeCommand<vscode.CompletionList>('vscode.executeCompletionItemProvider', doc.uri, new vscode.Position(1, 11));
    const labels = new Set(list.items.map((i) => (typeof i.label === 'string' ? i.label : i.label.label)));
    assert.ok(labels.has('PLAYER_PED_ID'));
    assert.ok(labels.has('Report'));
    assert.ok(!labels.has('SpawnPlayer'));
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
