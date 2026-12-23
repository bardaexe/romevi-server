// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// server.toml and the files it includes: what the TOML extension cannot know from the schema.
// Diagnostics for resources, categories and included files that are not there, and completion of
// their names.
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { isServerToml, scanResources, serverFolderOf } from '../folders';
import { TomlContext, checkLists } from '../toml/check';
import { entryAt, scan } from '../toml/scan';
import { Debouncer, range, toDiagnostics } from '../vscodeUtil';

const TOML: vscode.DocumentSelector = [{ language: 'toml', scheme: 'file' }];
/** The files of a server's folder nobody includes. */
const NOT_INCLUDED = new Set(['server.toml', 'secrets.toml', 'relay.toml']);

export class TomlFeatures implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly diagnostics = vscode.languages.createDiagnosticCollection('romevi-toml');
  private readonly debounce = new Debouncer(250);

  constructor() {
    const d = this.disposables;
    d.push(this.diagnostics);
    d.push(vscode.languages.registerCompletionItemProvider(TOML, { provideCompletionItems: (doc, pos) => this.complete(doc, pos) }, '"', "'"));
    d.push(vscode.workspace.onDidOpenTextDocument((doc) => this.check(doc)));
    d.push(vscode.workspace.onDidChangeTextDocument((e) => this.debounce.run(e.document.uri.toString(), () => this.check(e.document))));
    d.push(vscode.workspace.onDidCloseTextDocument((doc) => this.diagnostics.delete(doc.uri)));
    const watcher = vscode.workspace.createFileSystemWatcher('**/{manifest.pluto,manifest.lua,*.toml}', false, true, false);
    const again = () => this.debounce.run('all', () => this.checkAll());
    d.push(watcher, watcher.onDidCreate(again), watcher.onDidDelete(again));
    this.checkAll();
  }

  private checkAll(): void {
    for (const doc of vscode.workspace.textDocuments) this.check(doc);
  }

  private isOurs(document: vscode.TextDocument): boolean {
    return document.languageId === 'toml' && document.uri.scheme === 'file' && isServerToml(document.uri.fsPath, document.getText());
  }

  private context(document: vscode.TextDocument): TomlContext {
    const file = document.uri.fsPath;
    const server = serverFolderOf(file);
    const folder = server ?? path.dirname(file);
    return {
      resources: server ? scanResources(path.join(server, 'resources')) : undefined,
      exists: (relative) => fs.existsSync(path.join(folder, relative)),
    };
  }

  private check(document: vscode.TextDocument): void {
    if (!this.isOurs(document)) return;
    const findings = checkLists(scan(document.getText()), this.context(document));
    this.diagnostics.set(document.uri, toDiagnostics(document, findings));
  }

  /** Inside the quotes of a list's entry: the names it may be. */
  private complete(document: vscode.TextDocument, position: vscode.Position): vscode.CompletionItem[] | undefined {
    if (!this.isOurs(document)) return undefined;
    const lists = scan(document.getText());
    const offset = document.offsetAt(position);
    const resource = entryAt(lists.start, offset);
    const file = entryAt(lists.include, offset);
    const entry = resource ?? file;
    if (!entry) return undefined;
    const closed = entry.end > entry.start + 1 && /["']/.test(document.getText()[entry.end - 1] ?? '');
    const inside = range(document, entry.start + 1, closed ? entry.end - 1 : entry.end);
    const items = resource ? this.resourceItems(document) : this.fileItems(document);
    for (const item of items) item.range = inside;
    return items;
  }

  private resourceItems(document: vscode.TextDocument): vscode.CompletionItem[] {
    const { resources } = this.context(document);
    if (!resources) return [];
    return [
      ...[...resources.resources.keys()].map((name) => new vscode.CompletionItem(name, vscode.CompletionItemKind.Module)),
      ...[...resources.categories].map((name) => new vscode.CompletionItem(name, vscode.CompletionItemKind.Folder)),
    ];
  }

  private fileItems(document: vscode.TextDocument): vscode.CompletionItem[] {
    const own = document.uri.fsPath;
    const folder = serverFolderOf(own) ?? path.dirname(own);
    let files: string[];
    try {
      files = fs.readdirSync(folder);
    } catch {
      return [];
    }
    return files
      .filter((file) => file.endsWith('.toml') && !file.endsWith('.example.toml') && !NOT_INCLUDED.has(file) && path.join(folder, file) !== own)
      .map((file) => new vscode.CompletionItem(file, vscode.CompletionItemKind.File));
  }

  dispose(): void {
    this.debounce.dispose();
    for (const d of this.disposables) d.dispose();
  }
}
