// Lua scripts: native names in InvokeNative/AwaitNative strings (completion, hover, links,
// parameter hints), and the globals of in-game function bodies and legacy client scripts
// (completion; hover too when LuaLS is not set up). LuaLS does the rest.
import * as vscode from 'vscode';
import { ApiFunction, Native, Reference, Side } from '../api';
import { Definitions } from '../data';
import { functionMarkdown, functionSignature } from '../docs';
import { resourceFolderOf } from '../folders';
import { LuaAnalysis, checkLua } from '../lua/analysis';
import { LuaSetup } from '../luals/setup';
import { badge, docsUrl, nativeMarkdown, signature } from '../natives/model';
import { Resources } from '../resources';
import { Debouncer, docUrls, markdown, range, toDiagnostics } from '../vscodeUtil';

const LUA: vscode.DocumentSelector = [
  { language: 'lua', scheme: 'file' },
  { language: 'lua', scheme: 'untitled' },
];

interface NativeItem extends vscode.CompletionItem {
  native?: Native;
  fn?: ApiFunction;
}

export class LuaFeatures implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly diagnostics = vscode.languages.createDiagnosticCollection('romevi-lua');
  private readonly debounce = new Debouncer(300);
  private readonly cache = new Map<string, { version: number; analysis: LuaAnalysis }>();
  private signatureRegistration?: vscode.Disposable;

  constructor(
    private readonly definitions: Definitions,
    private readonly resources: Resources,
    private readonly luals: LuaSetup,
  ) {
    const d = this.disposables;
    d.push(this.diagnostics);
    d.push(vscode.languages.registerCompletionItemProvider(LUA, this.completion(), '"', "'", '_'));
    d.push(vscode.languages.registerHoverProvider(LUA, { provideHover: (doc, pos) => this.hover(doc, pos) }));
    d.push(vscode.languages.registerDocumentLinkProvider(LUA, { provideDocumentLinks: (doc) => this.links(doc) }));
    this.registerSignatures();
    d.push(vscode.workspace.onDidOpenTextDocument((doc) => this.check(doc)));
    d.push(vscode.workspace.onDidChangeTextDocument((e) => this.debounce.run(e.document.uri.toString(), () => this.check(e.document))));
    d.push(vscode.workspace.onDidCloseTextDocument((doc) => {
      this.diagnostics.delete(doc.uri);
      this.cache.delete(doc.uri.toString());
    }));
    d.push(definitions.onDidChange(() => this.checkAll()));
    this.checkAll();
    // LuaLS registers its own parameter hints when it starts; the newest provider is asked
    // first, so ours is registered again once LuaLS is up (it answers only in native calls).
    const ext = vscode.extensions.getExtension('sumneko.lua');
    if (ext) {
      void Promise.resolve(ext.activate()).then(() => setTimeout(() => this.registerSignatures(), 5000), () => undefined);
    }
  }

  private get ref(): Reference {
    return this.definitions.reference;
  }

  private registerSignatures(): void {
    this.signatureRegistration?.dispose();
    this.signatureRegistration = vscode.languages.registerSignatureHelpProvider(
      LUA,
      { provideSignatureHelp: (doc, pos) => this.signatureHelp(doc, pos) },
      { triggerCharacters: ['(', ','], retriggerCharacters: [','] },
    );
  }

  analysis(document: vscode.TextDocument): LuaAnalysis {
    const key = document.uri.toString();
    const cached = this.cache.get(key);
    if (cached && cached.version === document.version) return cached.analysis;
    const analysis = new LuaAnalysis(document.getText(), this.resources.kindOf(document.uri));
    this.cache.set(key, { version: document.version, analysis });
    return analysis;
  }

  checkAll(): void {
    this.cache.clear();
    for (const doc of vscode.workspace.textDocuments) this.check(doc);
  }

  check(document: vscode.TextDocument): void {
    // Only scripts of a resource (a folder with manifest.lua): other Lua is not ROME VI's.
    const outside = document.uri.scheme === 'file' && !resourceFolderOf(document.uri.fsPath);
    if (outside || document.languageId !== 'lua' || !vscode.workspace.getConfiguration('romevi').get<boolean>('lua.diagnostics', true)) {
      this.diagnostics.delete(document.uri);
      return;
    }
    const analysis = this.analysis(document);
    this.diagnostics.set(document.uri, toDiagnostics(document, checkLua(analysis, this.ref)));
  }

  private completion(): vscode.CompletionItemProvider<NativeItem> {
    return {
      provideCompletionItems: (document, position) => {
        const analysis = this.analysis(document);
        if (analysis.kind === 'manifest') return undefined;
        const offset = document.offsetAt(position);
        const inString = analysis.nativeStringAt(offset);
        if (inString) {
          const replace = range(document, inString.token.contentStart!, inString.token.contentEnd!);
          return this.nativeItems(replace, false);
        }
        const side = analysis.sideAt(offset);
        if (side === 'server') return undefined;
        // A bare name being typed, not a field.
        const token = analysis.tokenAt(offset);
        if (token && token.kind !== 'name') return undefined;
        const index = token ? analysis.tokens.indexOf(token) : -1;
        const prev = index > 0 ? analysis.tokens[index - 1] : undefined;
        if (prev && prev.kind === 'symbol' && (prev.value === '.' || prev.value === ':')) return undefined;
        const replace = token ? range(document, token.start, token.end) : undefined;
        return [...this.globalItems(side, replace), ...this.nativeItems(replace, true)];
      },
      resolveCompletionItem: (item) => {
        if (item.native) item.documentation = markdown(nativeMarkdown(item.native, docUrls().native));
        else if (item.fn) item.documentation = markdown(functionMarkdown(item.fn, docUrls()));
        return item;
      },
    };
  }

  private nativeItems(replace: vscode.Range | undefined, asCode: boolean): NativeItem[] {
    return this.ref.nativeList.map((native) => {
      const item: NativeItem = new vscode.CompletionItem(
        { label: native.name, detail: asCode ? `(${native.params.map((p) => p.name).join(', ')})` : undefined, description: badge(native) },
        asCode ? vscode.CompletionItemKind.Function : vscode.CompletionItemKind.Constant,
      );
      item.detail = signature(native);
      item.filterText = native.pascal_name ? `${native.name} ${native.pascal_name}` : native.name;
      item.sortText = `${native.refused ? '3' : native.fully_documented ? '1' : '2'}${native.name}`;
      if (native.refused) item.tags = [vscode.CompletionItemTag.Deprecated];
      if (replace) item.range = replace;
      item.native = native;
      return item;
    });
  }

  private globalItems(side: Side, replace: vscode.Range | undefined): NativeItem[] {
    const items: NativeItem[] = [];
    for (const fn of this.ref.globals[side].values()) {
      const kind =
        fn.kind === 'table' ? vscode.CompletionItemKind.Module : fn.kind === 'variable' ? vscode.CompletionItemKind.Variable : vscode.CompletionItemKind.Function;
      const item: NativeItem = new vscode.CompletionItem({ label: fn.name, description: fn.summary }, kind);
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
    const inString = analysis.nativeStringAt(offset);
    if (inString) {
      const native = this.ref.native(inString.token.value);
      if (!native) return undefined;
      return new vscode.Hover(markdown(nativeMarkdown(native, docUrls().native)), range(document, inString.token.contentStart!, inString.token.contentEnd!));
    }
    // Bare names: LuaLS shows these when it is set up.
    if (this.luals.active) return undefined;
    const token = analysis.tokenAt(offset);
    if (!token || token.kind !== 'name') return undefined;
    const side = analysis.sideAt(offset);
    const fn = this.ref.globals[side].get(token.value);
    if (fn) return new vscode.Hover(markdown(functionMarkdown(fn, docUrls())), range(document, token.start, token.end));
    if (side !== 'server') {
      const native = this.ref.native(token.value);
      if (native) return new vscode.Hover(markdown(nativeMarkdown(native, docUrls().native)), range(document, token.start, token.end));
    }
    return undefined;
  }

  private signatureHelp(document: vscode.TextDocument, position: vscode.Position): vscode.SignatureHelp | undefined {
    const analysis = this.analysis(document);
    const call = analysis.nativeCallAt(document.offsetAt(position));
    if (!call) return undefined;
    const native = this.ref.native(call.name);
    if (!native) return undefined;
    const leading = call.call.callee === 'Citizen.InvokeNative' ? '' : 'player, ';
    const params = native.params.map((p) => `${p.name}: ${p.type}`);
    const head = `${call.call.callee}(${leading}'${native.name}'`;
    const label = `${head}${params.length ? ', ' : ''}${params.join(', ')}): ${native.returns}`;
    const info = new vscode.SignatureInformation(label, markdown(nativeMarkdown(native, docUrls().native, { examples: false })));
    let at = head.length + (params.length ? 2 : 0);
    info.parameters = params.map((p) => {
      const param = new vscode.ParameterInformation([at, at + p.length]);
      at += p.length + 2;
      return param;
    });
    const help = new vscode.SignatureHelp();
    help.signatures = [info];
    help.activeSignature = 0;
    help.activeParameter = Math.min(call.argument, Math.max(0, params.length - 1));
    return help;
  }

  private links(document: vscode.TextDocument): vscode.DocumentLink[] {
    const analysis = this.analysis(document);
    const links: vscode.DocumentLink[] = [];
    const pattern = docUrls().native;
    for (const t of analysis.tokens) {
      if (t.kind !== 'string' || !t.closed || !analysis.nativeStringAt(t.contentStart!)) continue;
      const native = this.ref.native(t.value);
      if (!native) continue;
      const link = new vscode.DocumentLink(range(document, t.contentStart!, t.contentEnd!), vscode.Uri.parse(docsUrl(pattern, native)));
      link.tooltip = `Open the docs for ${native.name}`;
      links.push(link);
    }
    return links;
  }

  dispose(): void {
    this.signatureRegistration?.dispose();
    this.debounce.dispose();
    for (const d of this.disposables) d.dispose();
  }
}
