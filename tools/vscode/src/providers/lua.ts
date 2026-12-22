// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Scripts (.pluto and .lua, both language `lua`): the extension's own checks, and the globals of in-game function bodies
// (completion; hover too when LuaLS is not set up). LuaLS does the rest.
import * as vscode from 'vscode';
import { ApiFunction, Reference, Side } from '../api';
import { Definitions } from '../data';
import { functionMarkdown, functionSignature } from '../docs';
import { resourceFolderOf } from '../folders';
import { LuaAnalysis, checkLua } from '../lua/analysis';
import { LuaSetup } from '../luals/setup';
import { Resources } from '../resources';
import { Debouncer, docUrls, markdown, range, toDiagnostics } from '../vscodeUtil';

const LUA: vscode.DocumentSelector = [
  { language: 'lua', scheme: 'file' },
  { language: 'lua', scheme: 'untitled' },
];

interface GlobalItem extends vscode.CompletionItem {
  fn?: ApiFunction;
}

export class LuaFeatures implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly diagnostics = vscode.languages.createDiagnosticCollection('romevi-lua');
  private readonly debounce = new Debouncer(300);
  private readonly cache = new Map<string, { version: number; analysis: LuaAnalysis }>();

  constructor(
    private readonly definitions: Definitions,
    private readonly resources: Resources,
    private readonly luals: LuaSetup,
  ) {
    const d = this.disposables;
    d.push(this.diagnostics);
    d.push(vscode.languages.registerCompletionItemProvider(LUA, this.completion(), '_'));
    d.push(vscode.languages.registerHoverProvider(LUA, { provideHover: (doc, pos) => this.hover(doc, pos) }));
    d.push(vscode.workspace.onDidOpenTextDocument((doc) => this.check(doc)));
    d.push(vscode.workspace.onDidChangeTextDocument((e) => this.debounce.run(e.document.uri.toString(), () => this.check(e.document))));
    d.push(vscode.workspace.onDidCloseTextDocument((doc) => {
      this.diagnostics.delete(doc.uri);
      this.cache.delete(doc.uri.toString());
    }));
    d.push(definitions.onDidChange(() => this.checkAll()));
    this.checkAll();
  }

  private get ref(): Reference {
    return this.definitions.reference;
  }

  analysis(document: vscode.TextDocument): LuaAnalysis {
    const key = document.uri.toString();
    const cached = this.cache.get(key);
    if (cached && cached.version === document.version) return cached.analysis;
    const analysis = new LuaAnalysis(document.getText(), this.resources.kindOf(document.uri), this.resources.compatibleOf(document.uri));
    this.cache.set(key, { version: document.version, analysis });
    return analysis;
  }

  checkAll(): void {
    this.cache.clear();
    for (const doc of vscode.workspace.textDocuments) this.check(doc);
  }

  check(document: vscode.TextDocument): void {
    // Only scripts of a resource (a folder with a manifest): other Lua is not ROME VI's.
    const outside = document.uri.scheme === 'file' && !resourceFolderOf(document.uri.fsPath);
    if (outside || document.languageId !== 'lua' || !vscode.workspace.getConfiguration('romevi').get<boolean>('lua.diagnostics', true)) {
      this.diagnostics.delete(document.uri);
      return;
    }
    const analysis = this.analysis(document);
    this.diagnostics.set(document.uri, toDiagnostics(document, checkLua(analysis, this.ref)));
  }

  private completion(): vscode.CompletionItemProvider<GlobalItem> {
    return {
      provideCompletionItems: (document, position) => {
        const analysis = this.analysis(document);
        if (analysis.kind === 'manifest') return undefined;
        const offset = document.offsetAt(position);
        const side = analysis.sideAt(offset);
        if (side === 'server') return undefined;
        // A bare name being typed, not a field.
        const token = analysis.tokenAt(offset);
        if (token && token.kind !== 'name') return undefined;
        const index = token ? analysis.tokens.indexOf(token) : -1;
        const prev = index > 0 ? analysis.tokens[index - 1] : undefined;
        if (prev && prev.kind === 'symbol' && (prev.value === '.' || prev.value === ':')) return undefined;
        const replace = token ? range(document, token.start, token.end) : undefined;
        return this.globalItems(side, replace);
      },
      resolveCompletionItem: (item) => {
        if (item.fn) item.documentation = markdown(functionMarkdown(item.fn, docUrls()));
        return item;
      },
    };
  }

  private globalItems(side: Side, replace: vscode.Range | undefined): GlobalItem[] {
    const items: GlobalItem[] = [];
    for (const fn of this.ref.globals[side].values()) {
      const kind =
        fn.kind === 'table' ? vscode.CompletionItemKind.Module : fn.kind === 'variable' ? vscode.CompletionItemKind.Variable : vscode.CompletionItemKind.Function;
      const item: GlobalItem = new vscode.CompletionItem({ label: fn.name, description: fn.summary }, kind);
      item.detail = functionSignature(fn);
      item.sortText = `0${fn.name}`;
      if (replace) item.range = replace;
      item.fn = fn;
      items.push(item);
    }
    return items;
  }

  private hover(document: vscode.TextDocument, position: vscode.Position): vscode.Hover | undefined {
    const analysis = this.analysis(document);
    if (analysis.kind === 'manifest') return undefined;
    const offset = document.offsetAt(position);
    // Bare names: LuaLS shows these when it is set up.
    if (this.luals.active) return undefined;
    const token = analysis.tokenAt(offset);
    if (!token || token.kind !== 'name') return undefined;
    const side = analysis.sideAt(offset);
    const fn = this.ref.globals[side].get(token.value);
    if (fn) return new vscode.Hover(markdown(functionMarkdown(fn, docUrls())), range(document, token.start, token.end));
    return undefined;
  }

  dispose(): void {
    this.debounce.dispose();
    for (const d of this.disposables) d.dispose();
  }
}
