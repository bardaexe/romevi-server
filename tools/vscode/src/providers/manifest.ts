// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The manifest (manifest.pluto, or manifest.lua): completion of keys, of the resource's files
// and of `compatible_mode`'s values, hover on keys, and the server's checks as diagnostics.
import * as path from 'path';
import * as vscode from 'vscode';
import { ManifestKey, Reference } from '../api';
import { Definitions } from '../data';
import { manifestKeyMarkdown } from '../docs';
import { isManifestName, listFolder } from '../folders';
import { COMPATIBLE_SUMMARY, checkManifest } from '../manifest/check';
import { COMPATIBLE_MODE, COMPATIBLE_VALUES, ParsedManifest, parseManifest } from '../manifest/parse';
import { isScriptFile } from '../rules';
import { Debouncer, docUrls, markdown, range, toDiagnostics } from '../vscodeUtil';

const MANIFEST: vscode.DocumentSelector = [{ language: 'lua', pattern: '**/{manifest.pluto,manifest.lua}' }];
const MANIFEST_GLOB = '**/{manifest.pluto,manifest.lua}';

/** The snippet a key is inserted with. */
function keySnippet(key: ManifestKey, name: string): vscode.SnippetString {
  if (key.takes === 'list' && name.endsWith('s')) return new vscode.SnippetString(`${name} {\n\t'$1',\n}`);
  if (key.takes === 'list' || key.takes === 'string') return new vscode.SnippetString(`${name} '$1'`);
  return new vscode.SnippetString(`${name} '$1'`);
}

/** Which files a list's entries are, for completing them. */
const FILE_LISTS: Record<string, (file: string) => boolean> = {
  scripts: isScriptFile,
  script: isScriptFile,
  maps: isScriptFile,
  map: isScriptFile,
  files: () => true,
  file: () => true,
  ui_page: (f) => /\.html?$/i.test(f),
  dui_page: (f) => /\.html?$/i.test(f),
  dui_pages: (f) => /\.html?$/i.test(f),
  gfx_movie: (f) => /\.(gfx|swf)$/i.test(f),
  gfx_movies: (f) => /\.(gfx|swf)$/i.test(f),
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
    d.push(vscode.languages.registerHoverProvider(MANIFEST, { provideHover: (doc, pos) => this.hover(doc, pos) }));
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

  private get ref(): Reference {
    return this.definitions.reference;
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
    return doc.languageId === 'lua' && isManifestName(path.basename(doc.uri.fsPath));
  }

  check(document: vscode.TextDocument): void {
    if (!this.isManifest(document)) return;
    this.checkText(document.uri, document.getText(), document);
  }

  private checkText(uri: vscode.Uri, text: string, document?: vscode.TextDocument): void {
    const parsed = parseManifest(text);
    const folder = uri.scheme === 'file' ? listFolder(path.dirname(uri.fsPath)) : undefined;
    const findings = checkManifest(parsed, this.ref, folder);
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

  private complete(document: vscode.TextDocument, position: vscode.Position): vscode.CompletionItem[] | undefined {
    if (!this.isManifest(document)) return undefined;
    const offset = document.offsetAt(position);
    const parsed = parseManifest(document.getText());
    const inString = this.stringAt(parsed, offset);
    if (inString) {
      if (inString.key === COMPATIBLE_MODE) {
        const replace = range(document, inString.token.contentStart!, inString.token.contentEnd!);
        return COMPATIBLE_VALUES.map((value) => {
          const item = new vscode.CompletionItem(value, vscode.CompletionItemKind.EnumMember);
          item.range = replace;
          return item;
        });
      }
      const accept = FILE_LISTS[inString.key];
      if (!accept || document.uri.scheme !== 'file') return undefined;
      const dir = path.dirname(document.uri.fsPath);
      const replace = range(document, inString.token.contentStart!, inString.token.contentEnd!);
      return listFolder(dir)
        .files.filter((f) => !isManifestName(f) && accept(f))
        .map((f) => {
          const item = new vscode.CompletionItem(f, vscode.CompletionItemKind.File);
          item.range = replace;
          return item;
        });
    }
    // A key: at the start of a line, a name being typed or nothing yet.
    const line = document.lineAt(position.line).text.slice(0, position.character);
    if (!/^\s*[A-Za-z_]*$/.test(line)) return undefined;
    const word = document.getWordRangeAtPosition(position, /[A-Za-z_]+/);
    const items: vscode.CompletionItem[] = [];
    const seen = new Set<string>();
    for (const key of this.ref.api.manifest) {
      for (const name of [key.name, ...key.aliases]) {
        if (seen.has(name)) continue;
        seen.add(name);
        const item = new vscode.CompletionItem(
          { label: name, description: key.summary },
          vscode.CompletionItemKind.Property,
        );
        item.insertText = keySnippet(key, name);
        item.documentation = markdown(manifestKeyMarkdown(key, docUrls()));
        item.sortText = `0${name}`;
        if (word) item.range = word;
        items.push(item);
      }
    }
    if (!seen.has(COMPATIBLE_MODE)) {
      // Definitions older than the key: the extension still knows it.
      const item = new vscode.CompletionItem({ label: COMPATIBLE_MODE, description: COMPATIBLE_SUMMARY }, vscode.CompletionItemKind.Property);
      item.insertText = new vscode.SnippetString(`${COMPATIBLE_MODE} '\${1|on,off|}'`);
      item.sortText = `0${COMPATIBLE_MODE}`;
      if (word) item.range = word;
      items.push(item);
    }
    return items;
  }

  /** The quoted name at `offset`, and the key it is given to. */
  private stringAt(parsed: ParsedManifest, offset: number) {
    for (const call of parsed.calls) {
      for (const value of call.values) {
        for (const token of value.strings) {
          if (offset >= token.contentStart! && offset <= token.contentEnd!) return { key: call.key, token };
        }
      }
    }
    return undefined;
  }

  private hover(document: vscode.TextDocument, position: vscode.Position): vscode.Hover | undefined {
    if (!this.isManifest(document)) return undefined;
    const offset = document.offsetAt(position);
    const parsed = parseManifest(document.getText());
    for (const call of parsed.calls) {
      if (offset >= call.keyStart && offset <= call.keyEnd) {
        const key = this.ref.manifestKeys.get(call.key);
        if (!key) return undefined;
        return new vscode.Hover(markdown(manifestKeyMarkdown(key, docUrls())), range(document, call.keyStart, call.keyEnd));
      }
    }
    return undefined;
  }

  dispose(): void {
    this.debounce.dispose();
    this.slow.dispose();
    for (const d of this.disposables) d.dispose();
  }
}
