// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The extension's commands: New Resource, Open Docs for Symbol, Regenerate Definitions, and
// the definitions and Lua setup around them.
import { spawn } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { parseCfg, wordAt } from './cfg/parse';
import { Definitions } from './data';
import { referenceUrl } from './docs';
import { isDirectory, isFile, isManifestName } from './folders';
import { LuaSetup } from './luals/setup';
import { parseManifest } from './manifest/parse';
import { docsUrl } from './natives/model';
import { checkResourceName } from './rules';
import { SERVER_SCRIPT, scaffold } from './scaffold';
import { tokenAt, tokenize } from './lua/tokens';
import { docUrls } from './vscodeUtil';
import { CFG_LANGUAGE } from './providers/cfg';

export function registerCommands(context: vscode.ExtensionContext, definitions: Definitions, luals: LuaSetup, output: vscode.OutputChannel): void {
  const register = (id: string, fn: (...args: unknown[]) => unknown) => context.subscriptions.push(vscode.commands.registerCommand(id, fn));
  register('romevi.newResource', (uri) => newResource(uri instanceof vscode.Uri ? uri : undefined));
  register('romevi.openDocs', () => openDocs(definitions));
  register('romevi.regenerateDefinitions', () => regenerate(definitions, luals, output));
  register('romevi.useBundledDefinitions', async () => {
    await definitions.useBundled();
    luals.writeFiles();
    void vscode.window.showInformationMessage('ROME VI: using the definitions shipped with the extension.');
  });
  register('romevi.setUpLua', () => luals.offer(true));
  register('romevi.removeLuaSetup', async () => {
    await luals.unconfigure();
    void vscode.window.showInformationMessage('ROME VI: the Lua library and plugin are out of this workspace\'s settings.');
  });
}

/** Where new resources go: the folder clicked, or a workspace's `resources` folder, or asked. */
async function targetFolder(clicked?: vscode.Uri): Promise<string | undefined> {
  if (clicked && isDirectory(clicked.fsPath)) return clicked.fsPath;
  const candidates: string[] = [];
  for (const folder of vscode.workspace.workspaceFolders ?? []) {
    const root = folder.uri.fsPath;
    if (path.basename(root) === 'resources') candidates.push(root);
    if (isDirectory(path.join(root, 'resources'))) candidates.push(path.join(root, 'resources'));
  }
  if (candidates.length === 1) return candidates[0];
  const picked = await vscode.window.showOpenDialog({
    canSelectFolders: true,
    canSelectFiles: false,
    openLabel: 'Make the resource here',
    defaultUri: candidates[0] ? vscode.Uri.file(candidates[0]) : vscode.workspace.workspaceFolders?.[0]?.uri,
  });
  return picked?.[0]?.fsPath;
}

async function newResource(clicked?: vscode.Uri): Promise<void> {
  const parent = await targetFolder(clicked);
  if (!parent) return;
  const name = await vscode.window.showInputBox({
    title: 'ROME VI: New Resource',
    prompt: "The resource's name: its folder's name, and what server.cfg's `ensure` takes",
    placeHolder: 'my-resource',
    validateInput: (value) => checkResourceName(value) ?? (fs.existsSync(path.join(parent, value)) ? `${value} already exists here` : undefined),
  });
  if (!name) return;
  const kind = await vscode.window.showQuickPick(
    [
      { label: 'Server script', description: 'manifest.pluto and server.pluto', page: false },
      { label: 'Server script and a page', description: 'with ui_page: an HTML page over the game', page: true },
    ],
    { title: 'What the resource has' },
  );
  if (!kind) return;
  const dir = path.join(parent, name);
  for (const [file, text] of Object.entries(scaffold({ name, page: kind.page }))) {
    const full = path.join(dir, file);
    fs.mkdirSync(path.dirname(full), { recursive: true });
    fs.writeFileSync(full, text, { flag: 'wx' });
  }
  const doc = await vscode.workspace.openTextDocument(path.join(dir, SERVER_SCRIPT));
  await vscode.window.showTextDocument(doc);
  void vscode.window.showInformationMessage(`ROME VI: ${name} is ready. Add \`ensure ${name}\` to server.cfg to start it.`);
  await offerGitAttributes(dir);
}

/** The line that makes GitHub show `.pluto` files with Lua's colours and count them as Lua. */
export const LINGUIST_LINE = '*.pluto linguist-language=Lua';

/** The root of the git repository `dir` is in, if any. */
function gitRoot(dir: string): string | undefined {
  let at = dir;
  for (;;) {
    if (fs.existsSync(path.join(at, '.git'))) return at;
    const parent = path.dirname(at);
    if (parent === at) return undefined;
    at = parent;
  }
}

/** Offers to add LINGUIST_LINE to the .gitattributes of the repository the resource is in. */
async function offerGitAttributes(dir: string): Promise<void> {
  const root = gitRoot(dir);
  if (!root) return;
  const file = path.join(root, '.gitattributes');
  const text = isFile(file) ? fs.readFileSync(file, 'utf8') : '';
  if (text.split(/\r?\n/).some((line) => line.trim().startsWith('*.pluto '))) return;
  const add = 'Add it';
  const answer = await vscode.window.showInformationMessage(
    `GitHub shows .pluto files as plain text. Add \`${LINGUIST_LINE}\` to ${path.relative(path.dirname(root), file)} so it shows them with Lua's colours?`,
    add,
    'No',
  );
  if (answer !== add) return;
  fs.writeFileSync(file, text + (text && !text.endsWith('\n') ? '\n' : '') + LINGUIST_LINE + '\n');
}

/** The reference entry under the cursor, as an id (`ref:native/X`, `ref:function/Y`, ...). */
function symbolAt(definitions: Definitions, editor: vscode.TextEditor): string | undefined {
  const ref = definitions.reference;
  const doc = editor.document;
  const offset = doc.offsetAt(editor.selection.active);
  if (doc.languageId === CFG_LANGUAGE) {
    const lineNo = editor.selection.active.line;
    const [line] = parseCfg(doc.lineAt(lineNo).text);
    const { index, word } = wordAt(line!, editor.selection.active.character);
    if (!word) return undefined;
    if (index === 0) return ref.commands.get(word.value)?.id;
    if (index === 1 && line!.words[0]?.value === 'set') return ref.settings.get(word.value)?.id;
    return undefined;
  }
  if (doc.languageId !== 'lua') return undefined;
  const manifest = isManifestName(path.basename(doc.uri.fsPath));
  const tokens = tokenize(doc.getText(), { compatible: manifest });
  const token = tokenAt(tokens, offset);
  if (!token) return undefined;
  const value = token.value;
  if (manifest) {
    const call = parseManifest(doc.getText()).calls.find((c) => offset >= c.keyStart && offset <= c.keyEnd);
    if (call) return ref.manifestKeys.get(call.key)?.id;
  }
  if (token.kind === 'string') {
    const native = ref.native(value);
    if (native) return native.id;
    return undefined;
  }
  if (token.kind !== 'name') return undefined;
  // `Player.Get`, `player:Spawn`: the member when the reference has it.
  const index = tokens.indexOf(token);
  const before = tokens[index - 1];
  const owner = tokens[index - 2];
  if (before && owner && before.value === '.' && owner.kind === 'name') {
    const dotted = ref.entries.find((f) => f.name === `${owner.value}.${value}`);
    if (dotted) return dotted.id;
  }
  const fn = ref.globals.server.get(value) ?? ref.globals.ingame.get(value);
  if (fn) return fn.id;
  const method = ref.entries.find((f) => f.kind === 'method' && f.name.endsWith(`:${value}`));
  if (method && before?.value === ':') return method.id;
  return ref.native(value)?.id;
}

async function openDocs(definitions: Definitions): Promise<void> {
  const urls = docUrls();
  const editor = vscode.window.activeTextEditor;
  let id = editor ? symbolAt(definitions, editor) : undefined;
  if (!id) {
    const ref = definitions.reference;
    type Item = vscode.QuickPickItem & { id: string };
    const items: Item[] = [
      ...ref.entries.map((f) => ({ label: f.name, description: f.kind === 'table' ? 'class' : f.kind, detail: f.summary, id: f.id })),
      ...ref.api.commands.map((c) => ({ label: c.name, description: 'command', detail: c.summary, id: c.id })),
      ...ref.api.settings.map((s) => ({ label: s.name, description: 'setting', detail: s.summary, id: s.id })),
      ...ref.api.manifest.map((m) => ({ label: m.name, description: 'manifest key', detail: m.summary, id: m.id })),
      ...ref.nativeList.map((n) => ({ label: n.name, description: `native · ${n.namespace}`, id: n.id })),
    ];
    const picked = await vscode.window.showQuickPick(items, { title: 'ROME VI: Open Docs', matchOnDescription: true, placeHolder: 'A function, hook, command, setting, manifest key or native' });
    id = picked?.id;
  }
  if (!id) return;
  const url = id.startsWith('ref:native/') ? docsUrl(urls.native, id.slice('ref:native/'.length)) : referenceUrl(urls, id);
  if (url) await vscode.env.openExternal(vscode.Uri.parse(url));
}

/** The romevi-server checkout to regenerate from: the setting, a workspace folder that is one, or asked. */
async function checkoutPath(): Promise<string | undefined> {
  const isCheckout = (p: string) => fs.existsSync(path.join(p, 'crates', 'romevi-api', 'Cargo.toml'));
  const config = vscode.workspace.getConfiguration('romevi');
  const configured = config.get<string>('serverCheckout');
  if (configured) {
    if (isCheckout(configured)) return configured;
    void vscode.window.showErrorMessage(`ROME VI: ${configured} (romevi.serverCheckout) is not a romevi-server checkout: it has no crates/romevi-api.`);
    return undefined;
  }
  for (const folder of vscode.workspace.workspaceFolders ?? []) {
    let dir = folder.uri.fsPath;
    for (let i = 0; i < 4; i++) {
      if (isCheckout(dir)) return dir;
      const parent = path.dirname(dir);
      if (parent === dir) break;
      dir = parent;
    }
  }
  const picked = await vscode.window.showOpenDialog({ canSelectFolders: true, canSelectFiles: false, openLabel: 'Use this romevi-server checkout' });
  const dir = picked?.[0]?.fsPath;
  if (!dir) return undefined;
  if (!isCheckout(dir)) {
    void vscode.window.showErrorMessage(`ROME VI: ${dir} is not a romevi-server checkout: it has no crates/romevi-api.`);
    return undefined;
  }
  await config.update('serverCheckout', dir, vscode.ConfigurationTarget.Global);
  return dir;
}

async function regenerate(definitions: Definitions, luals: LuaSetup, output: vscode.OutputChannel): Promise<void> {
  const checkout = await checkoutPath();
  if (!checkout) return;
  output.show(true);
  output.appendLine(`> cargo run -p romevi-api   (in ${checkout})`);
  const ok = await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Notification, title: 'ROME VI: regenerating the definitions (cargo run -p romevi-api)', cancellable: true },
    (_progress, token) =>
      new Promise<boolean>((resolve) => {
        const child = spawn('cargo', ['run', '-p', 'romevi-api'], { cwd: checkout, shell: process.platform === 'win32' });
        token.onCancellationRequested(() => child.kill());
        child.stdout.on('data', (d: Buffer) => output.append(d.toString()));
        child.stderr.on('data', (d: Buffer) => output.append(d.toString()));
        child.on('error', (error) => {
          output.appendLine(`cargo could not start: ${error.message}`);
          resolve(false);
        });
        child.on('close', (code) => resolve(code === 0));
      }),
  );
  if (!ok) {
    void vscode.window.showErrorMessage('ROME VI: cargo run -p romevi-api failed; the output has why. The definitions are unchanged.');
    return;
  }
  try {
    await definitions.useRegenerated(path.join(checkout, 'docs', 'api'));
    luals.writeFiles();
  } catch (error) {
    void vscode.window.showErrorMessage(`ROME VI: the regenerated definitions could not be read: ${(error as Error).message}`);
    return;
  }
  const ref = definitions.reference;
  void vscode.window.showInformationMessage(
    `ROME VI: definitions regenerated from ${checkout} (protocol ${ref.api.protocol}, ${ref.api.counts.members ?? 0} members, ${ref.nativeList.length} natives). "ROME VI: Use Bundled Definitions" goes back.`,
  );
}
