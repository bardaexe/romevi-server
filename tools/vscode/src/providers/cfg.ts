// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// server.cfg (and the other .cfg files of a server's folder): completion of commands, settings
// and their values, argument hints, hover, and the server's checks as diagnostics.
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { ApiCommand, Reference } from '../api';
import { CfgContext, checkCfg, settingChoices, settingRange } from '../cfg/check';
import { CfgLine, parseCfg, wordAt } from '../cfg/parse';
import { Definitions } from '../data';
import { commandMarkdown, settingMarkdown } from '../docs';
import { isServerCfg, scanResources, serverFolderOf } from '../folders';
import { Debouncer, docUrls, markdown, range, toDiagnostics } from '../vscodeUtil';

export const CFG_LANGUAGE = 'romevi-cfg';
const CFG: vscode.DocumentSelector = [{ language: CFG_LANGUAGE }];

export class CfgFeatures implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly diagnostics = vscode.languages.createDiagnosticCollection('romevi-cfg');
  private readonly debounce = new Debouncer(250);

  constructor(private readonly definitions: Definitions) {
    const d = this.disposables;
    d.push(this.diagnostics);
    d.push(vscode.languages.registerCompletionItemProvider(CFG, { provideCompletionItems: (doc, pos) => this.complete(doc, pos) }, ' ', '.'));
    d.push(vscode.languages.registerHoverProvider(CFG, { provideHover: (doc, pos) => this.hover(doc, pos) }));
    d.push(
      vscode.languages.registerSignatureHelpProvider(CFG, { provideSignatureHelp: (doc, pos) => this.signature(doc, pos) }, { triggerCharacters: [' '], retriggerCharacters: [' '] }),
    );
    d.push(vscode.workspace.onDidOpenTextDocument((doc) => this.adopt(doc)));
    d.push(vscode.workspace.onDidChangeTextDocument((e) => this.debounce.run(e.document.uri.toString(), () => this.check(e.document))));
    d.push(vscode.workspace.onDidCloseTextDocument((doc) => this.diagnostics.delete(doc.uri)));
    d.push(definitions.onDidChange(() => this.checkAll()));
    const watcher = vscode.workspace.createFileSystemWatcher('**/{manifest.pluto,manifest.lua,*.cfg}', false, true, false);
    d.push(watcher, watcher.onDidCreate(() => this.debounce.run('all', () => this.checkAll())), watcher.onDidDelete(() => this.debounce.run('all', () => this.checkAll())));
    for (const doc of vscode.workspace.textDocuments) this.adopt(doc);
  }

  private get ref(): Reference {
    return this.definitions.reference;
  }

  /** A .cfg file of a server's folder is server.cfg's language; then it is checked. */
  private adopt(document: vscode.TextDocument): void {
    if (
      document.languageId !== CFG_LANGUAGE &&
      document.uri.scheme === 'file' &&
      document.uri.fsPath.toLowerCase().endsWith('.cfg') &&
      vscode.workspace.getConfiguration('romevi').get<boolean>('cfg.detect', true) &&
      isServerCfg(document.uri.fsPath)
    ) {
      void vscode.languages.setTextDocumentLanguage(document, CFG_LANGUAGE);
      return; // Opened again with the new language.
    }
    this.check(document);
  }

  private checkAll(): void {
    for (const doc of vscode.workspace.textDocuments) this.check(doc);
  }

  private context(document: vscode.TextDocument): CfgContext {
    if (document.uri.scheme !== 'file') return {};
    const file = document.uri.fsPath;
    const server = serverFolderOf(file);
    const dir = server ?? path.dirname(file);
    return {
      resources: server ? scanResources(path.join(server, 'resources')) : undefined,
      exists: (relative) => fs.existsSync(path.join(dir, relative)),
    };
  }

  check(document: vscode.TextDocument): void {
    if (document.languageId !== CFG_LANGUAGE) return;
    const findings = checkCfg(parseCfg(document.getText()), this.ref, this.context(document));
    this.diagnostics.set(document.uri, toDiagnostics(document, findings));
  }

  private lineAt(document: vscode.TextDocument, position: vscode.Position): CfgLine {
    const text = document.lineAt(position.line).text;
    const [line] = parseCfg(text);
    const base = document.offsetAt(new vscode.Position(position.line, 0));
    // Offsets of the one-line parse are from the line's start: make them the document's.
    return {
      ...line!,
      start: base,
      end: base + text.length,
      words: line!.words.map((w) => ({ ...w, start: w.start + base, end: w.end + base })),
      comment: line!.comment === undefined ? undefined : line!.comment + base,
    };
  }

  private complete(document: vscode.TextDocument, position: vscode.Position): vscode.CompletionItem[] | undefined {
    const line = this.lineAt(document, position);
    const offset = document.offsetAt(position);
    if (line.comment !== undefined && offset > line.comment) return undefined;
    const { index, word } = wordAt(line, offset);
    const replace = word ? range(document, word.start, word.end) : undefined;
    if (index === 0) return this.commandItems(replace);
    const command = this.ref.cfgCommands.get(line.words[0]!.value);
    if (!command) return undefined;
    const argument = index - 1;
    const values = this.valueItems(document, command, argument, line);
    for (const item of values) if (replace) item.range = replace;
    return values;
  }

  private commandItems(replace: vscode.Range | undefined): vscode.CompletionItem[] {
    return [...this.ref.cfgCommands.values()].map((command) => {
      const item = new vscode.CompletionItem({ label: command.name, description: command.summary }, vscode.CompletionItemKind.Keyword);
      const params = command.name === 'set' ? ['${1:name}', '${2:value}'] : command.params.filter((p) => !p.optional || command.params.length === 1).map((p, i) =>
        p.choices.length ? `\${${i + 1}|${p.choices.join(',')}|}` : `\${${i + 1}:${p.name}}`,
      );
      item.insertText = new vscode.SnippetString([command.name, ...params].join(' '));
      item.documentation = markdown(commandMarkdown(command, docUrls()));
      item.detail = command.usage;
      if (command.status !== 'active') item.tags = [vscode.CompletionItemTag.Deprecated];
      item.sortText = `${command.status === 'active' ? '0' : '1'}${command.name}`;
      item.command = { command: 'editor.action.triggerParameterHints', title: '' };
      if (replace) item.range = replace;
      return item;
    });
  }

  private valueItems(document: vscode.TextDocument, command: ApiCommand, argument: number, line: CfgLine): vscode.CompletionItem[] {
    const ref = this.ref;
    if (command.name === 'set') {
      if (argument === 0) {
        return [...ref.settings.values()].map((s) => {
          const item = new vscode.CompletionItem({ label: s.name, description: s.summary }, vscode.CompletionItemKind.Property);
          item.documentation = markdown(settingMarkdown(s, docUrls()));
          item.detail = s.takes;
          if (s.status !== 'active') item.tags = [vscode.CompletionItemTag.Deprecated];
          item.sortText = `${s.status === 'active' ? '0' : '1'}${s.name}`;
          return item;
        });
      }
      const setting = ref.settings.get(line.words[1]?.value ?? '');
      if (!setting || argument !== 1) return [];
      const values = new Set<string>(settingChoices(setting));
      if (setting.default !== null) values.add(setting.default);
      const r = settingRange(setting);
      if (r) {
        values.add(String(r.min));
        values.add(String(r.max));
      }
      return [...values].map((v) => {
        const item = new vscode.CompletionItem(
          { label: `"${v}"`, description: v === setting.default ? 'default' : undefined },
          vscode.CompletionItemKind.Value,
        );
        item.insertText = `"${v}"`;
        return item;
      });
    }
    const param = command.params[argument];
    if (!param) return [];
    if (param.choices.length) return param.choices.map((c) => new vscode.CompletionItem(c, vscode.CompletionItemKind.EnumMember));
    if (param.type === 'resource') {
      const context = this.context(document);
      if (!context.resources) return [];
      const items = [...context.resources.resources.keys()].map((name) => new vscode.CompletionItem(name, vscode.CompletionItemKind.Module));
      for (const category of context.resources.categories) items.push(new vscode.CompletionItem(category, vscode.CompletionItemKind.Folder));
      return items;
    }
    if (command.name === 'exec' && document.uri.scheme === 'file') {
      const dir = serverFolderOf(document.uri.fsPath) ?? path.dirname(document.uri.fsPath);
      try {
        return fs.readdirSync(dir).filter((f) => f.endsWith('.cfg') && path.join(dir, f) !== document.uri.fsPath).map((f) => new vscode.CompletionItem(f, vscode.CompletionItemKind.File));
      } catch {
        return [];
      }
    }
    if (param.name === 'principal' || param.name === 'parent' || param.name === 'child') {
      return ref.api.principals.map((p) => {
        const item = new vscode.CompletionItem({ label: p.name, description: p.summary }, vscode.CompletionItemKind.Reference);
        const hole = /<([^>]+)>/.exec(p.name);
        if (hole) item.insertText = new vscode.SnippetString(p.name.replace(`<${hole[1]}>`, `\${1:${hole[1]}}`));
        return item;
      });
    }
    if (param.name === 'object') {
      return ref.api.aces.map((a) => new vscode.CompletionItem({ label: a.object, description: a.summary }, vscode.CompletionItemKind.Reference));
    }
    if (command.default !== null) return [new vscode.CompletionItem({ label: command.default, description: 'default' }, vscode.CompletionItemKind.Value)];
    return [];
  }

  private hover(document: vscode.TextDocument, position: vscode.Position): vscode.Hover | undefined {
    const line = this.lineAt(document, position);
    const offset = document.offsetAt(position);
    const { index, word } = wordAt(line, offset);
    if (!word) return undefined;
    const r = range(document, word.start, word.end);
    if (index === 0) {
      const command = this.ref.cfgCommands.get(word.value) ?? this.ref.commands.get(word.value);
      return command ? new vscode.Hover(markdown(commandMarkdown(command, docUrls())), r) : undefined;
    }
    if (index === 1 && line.words[0]?.value === 'set') {
      const setting = this.ref.settings.get(word.value);
      return setting ? new vscode.Hover(markdown(settingMarkdown(setting, docUrls())), r) : undefined;
    }
    return undefined;
  }

  private signature(document: vscode.TextDocument, position: vscode.Position): vscode.SignatureHelp | undefined {
    const line = this.lineAt(document, position);
    const offset = document.offsetAt(position);
    if (line.comment !== undefined && offset > line.comment) return undefined;
    const head = line.words[0];
    if (!head || offset <= head.end) return undefined;
    const command = this.ref.cfgCommands.get(head.value);
    if (!command) return undefined;
    const { index } = wordAt(line, offset);
    let params = command.params.map((p) => ({ label: p.optional && command.name !== 'set' ? `[${p.name}]` : `<${p.name}>`, doc: p.doc + (p.choices.length ? ` (${p.choices.join(', ')})` : '') }));
    let doc = command.summary;
    if (command.name === 'set') {
      const setting = this.ref.settings.get(line.words[1]?.value ?? '');
      params = [
        { label: setting ? setting.name : '<name>', doc: 'A setting, or a variable resources read with Server.GetSetting' },
        { label: `<${setting ? setting.takes : 'value'}>`, doc: setting ? setting.summary : 'The value, in quotes' },
      ];
      if (setting) doc = setting.summary;
    }
    const labels = params.map((p) => p.label);
    const label = [command.name, ...labels].join(' ');
    const info = new vscode.SignatureInformation(label, markdown(doc));
    let at = command.name.length + 1;
    info.parameters = params.map((p) => {
      const param = new vscode.ParameterInformation([at, at + p.label.length], markdown(p.doc));
      at += p.label.length + 1;
      return param;
    });
    const help = new vscode.SignatureHelp();
    help.signatures = [info];
    help.activeSignature = 0;
    help.activeParameter = Math.min(Math.max(0, index - 1), Math.max(0, params.length - 1));
    return help;
  }

  dispose(): void {
    this.debounce.dispose();
    for (const d of this.disposables) d.dispose();
  }
}
