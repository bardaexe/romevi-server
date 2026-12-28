// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The manifest (manifest.toml): completion of the resource's files inside its lists, and the
// server's checks as diagnostics. Its keys, their docs and the kinds of their values come from
// the manifest's schema, through the TOML extension.
import * as path from 'path';
import * as vscode from 'vscode';
import { Definitions } from '../data';
import { MANIFEST_NAME, isManifestName, listFolder } from '../folders';
import { checkManifest } from '../manifest/check';
import { ownKeys } from '../manifest/parse';
import { isScriptFile } from '../rules';
import { Entry, entryAt, inside, readKeys } from '../toml/scan';
import { Debouncer, range, toDiagnostics } from '../vscodeUtil';

const MANIFEST_GLOB = `**/${MANIFEST_NAME}`;
const MANIFEST: vscode.DocumentSelector = [{ language: 'toml', pattern: MANIFEST_GLOB }];

const isPage = (file: string) => /\.html?$/i.test(file);
/** Which files a key's names are, for completing them. */
const FILE_KEYS: Record<string, (file: string) => boolean> = {
  scripts: isScriptFile,
  maps: isScriptFile,
  files: () => true,
  ui_page: isPage,
  dui_pages: isPage,
  gfx_movies: (file) => /\.(gfx|swf)$/i.test(file),
};

export class ManifestFeatures implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly diagnostics = vscode.languages.createDiagnosticCollection('romevi-manifest');
  private readonly debounce = new Debouncer(250);
  private readonly slow = new Debouncer(1000);

  constructor(private readonly definitions: Definitions) {
    const d = this.disposables;
    d.push(this.diagnostics);
    d.push(vscode.languages.registerCompletionItemProvider(MANIFEST, { provideCompletionItems: (doc, pos) => this.complete(doc, pos) }, "'", '"', '/'));
    d.push(vscode.workspace.onDidOpenTextDocument((doc) => this.check(doc)));
    d.push(vscode.workspace.onDidChangeTextDocument((e) => this.debounce.run(e.document.uri.toString(), () => this.check(e.document))));
    d.push(definitions.onDidChange(() => {
      this.checkAll();
      void this.checkWorkspace();
    }));
    // A file added, removed or renamed in a resource changes what its manifest finds.
    const watcher = vscode.workspace.createFileSystemWatcher('**/*', false, true, false);
    d.push(watcher);
    const recheck = () =>
      this.slow.run('files', () => {
        this.checkAll();
        void this.checkWorkspace();
      });
    d.push(watcher.onDidCreate(recheck), watcher.onDidDelete(recheck));
    this.checkAll();
    void this.checkWorkspace();
  }

  /** Checks every manifest of the workspace, open or not, so problems show in the Problems view. */
  private async checkWorkspace(): Promise<void> {
    const files = await vscode.workspace.findFiles(MANIFEST_GLOB, '**/{node_modules,.git}/**', 2000);
    const found = new Set(files.map((u) => u.toString()));
    this.diagnostics.forEach((uri) => {
      if (!found.has(uri.toString()) && !vscode.workspace.textDocuments.some((d) => d.uri.toString() === uri.toString())) this.diagnostics.delete(uri);
    });
    for (const uri of files) {
      if (vscode.workspace.textDocuments.some((d) => d.uri.toString() === uri.toString())) continue;
      try {
        const bytes = await vscode.workspace.fs.readFile(uri);
        this.checkText(uri, Buffer.from(bytes).toString('utf8'));
      } catch {
        // Unreadable: nothing to say.
      }
    }
  }

  private checkAll(): void {
    for (const doc of vscode.workspace.textDocuments) this.check(doc);
  }

  private isManifest(doc: vscode.TextDocument): boolean {
    return doc.languageId === 'toml' && isManifestName(path.basename(doc.uri.fsPath));
  }

  check(document: vscode.TextDocument): void {
    if (!this.isManifest(document)) return;
    this.checkText(document.uri, document.getText(), document);
  }

  private checkText(uri: vscode.Uri, text: string, document?: vscode.TextDocument): void {
    const folder = uri.scheme === 'file' ? listFolder(path.dirname(uri.fsPath)) : undefined;
    const findings = checkManifest(text, this.definitions.reference, folder);
    if (document) {
      this.diagnostics.set(uri, toDiagnostics(document, findings));
    } else {
      // Not open: positions from the text itself.
      const lines = text.split('\n');
      const at = (offset: number) => {
        let line = 0;
        let rest = offset;
        while (line < lines.length && rest > lines[line]!.length) {
          rest -= lines[line]!.length + 1;
          line++;
        }
        return new vscode.Position(line, rest);
      };
      const fake = { positionAt: at } as unknown as vscode.TextDocument;
      this.diagnostics.set(uri, toDiagnostics(fake, findings));
    }
  }

  /** Inside the quotes of a key that names files: the resource's files of that kind. */
  private complete(document: vscode.TextDocument, position: vscode.Position): vscode.CompletionItem[] | undefined {
    if (!this.isManifest(document) || document.uri.scheme !== 'file') return undefined;
    const named = this.nameAt(document.getText(), document.offsetAt(position));
    if (!named) return undefined;
    const quoted = inside(document.getText(), named.entry);
    return listFolder(path.dirname(document.uri.fsPath))
      .files.filter((file) => !isManifestName(file) && named.accept(file))
      .map((file) => {
        const item = new vscode.CompletionItem(file, vscode.CompletionItemKind.File);
        item.range = range(document, quoted.start, quoted.end);
        return item;
      });
  }

  /** The quoted name at `offset`, and which files it may be. */
  private nameAt(text: string, offset: number): { entry: Entry; accept: (file: string) => boolean } | undefined {
    for (const key of ownKeys(readKeys(text))) {
      const accept = FILE_KEYS[key.name];
      const list = key.list ?? (key.text && { entries: [key.text], start: key.text.start, end: key.text.end });
      const entry = entryAt(list, offset);
      if (accept && entry) return { entry, accept };
    }
    return undefined;
  }

  dispose(): void {
    this.debounce.dispose();
    this.slow.dispose();
    for (const d of this.disposables) d.dispose();
  }
}
