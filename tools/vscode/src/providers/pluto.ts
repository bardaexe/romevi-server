// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Pluto's own syntax errors and warnings on scripts, as the server would compile them: every
// .pluto and .lua file of a resource (a folder with a manifest), and every .pluto file anywhere.
// A .lua file outside a resource may be Lua for something else and is left alone. Only in a
// trusted workspace: the check runs Pluto's compiler (in a worker, with a time limit).
import * as path from 'path';
import * as vscode from 'vscode';
import { isManifestName, resourceFolderOf } from '../folders';
import { PlutoChecker, PlutoProblem, SOURCE, isCheckedFile } from '../pluto/check';
import { Resources } from '../resources';
import { Debouncer } from '../vscodeUtil';

const SEVERITY: Record<PlutoProblem['severity'], vscode.DiagnosticSeverity> = {
  error: vscode.DiagnosticSeverity.Error,
  warning: vscode.DiagnosticSeverity.Warning,
  information: vscode.DiagnosticSeverity.Information,
};

export class PlutoCheck implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly diagnostics = vscode.languages.createDiagnosticCollection('romevi-pluto');
  private readonly debounce = new Debouncer(400);
  private readonly checker: PlutoChecker;

  constructor(context: vscode.ExtensionContext, private readonly resources: Resources) {
    this.checker = new PlutoChecker(path.join(context.extensionPath, 'dist', 'pluto-worker.js'));
    const d = this.disposables;
    d.push(this.diagnostics);
    d.push(vscode.workspace.onDidOpenTextDocument((doc) => void this.check(doc)));
    d.push(vscode.workspace.onDidChangeTextDocument((e) => this.debounce.run(e.document.uri.toString(), () => void this.check(e.document))));
    d.push(vscode.workspace.onDidCloseTextDocument((doc) => this.diagnostics.delete(doc.uri)));
    d.push(vscode.workspace.onDidGrantWorkspaceTrust(() => this.checkAll()));
    // A manifest's compatible_mode changes how its scripts read.
    d.push(vscode.workspace.onDidSaveTextDocument((doc) => {
      if (isManifestName(path.basename(doc.uri.fsPath))) this.checkAll();
    }));
    this.checkAll();
  }

  private checkAll(): void {
    for (const doc of vscode.workspace.textDocuments) void this.check(doc);
  }

  private wanted(document: vscode.TextDocument): boolean {
    if (!vscode.workspace.isTrusted || document.languageId !== 'lua') return false;
    if (document.uri.scheme !== 'file') return false;
    const file = document.uri.fsPath;
    return isCheckedFile(file, resourceFolderOf(file) !== undefined);
  }

  async check(document: vscode.TextDocument): Promise<void> {
    if (!this.wanted(document)) {
      this.diagnostics.delete(document.uri);
      return;
    }
    const version = document.version;
    const compatible = this.resources.compatibleOf(document.uri);
    const problems = await this.checker.check(document.getText(), { compatible });
    // Typed on meanwhile, or closed: a newer check (or none) is due.
    if (document.isClosed || document.version !== version) return;
    if (!problems) {
      this.diagnostics.delete(document.uri);
      return;
    }
    this.diagnostics.set(document.uri, problems.map((p) => toDiagnostic(document, p)));
  }

  dispose(): void {
    this.debounce.dispose();
    this.checker.dispose();
    for (const d of this.disposables) d.dispose();
  }
}

function toDiagnostic(document: vscode.TextDocument, problem: PlutoProblem): vscode.Diagnostic {
  const line = Math.min(problem.line, document.lineCount - 1);
  const range = new vscode.Range(line, problem.startColumn, line, Math.max(problem.endColumn, problem.startColumn));
  const diagnostic = new vscode.Diagnostic(range, problem.message, SEVERITY[problem.severity]);
  diagnostic.source = SOURCE;
  diagnostic.code = problem.code;
  return diagnostic;
}
