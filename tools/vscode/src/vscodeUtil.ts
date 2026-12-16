// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// Small bridges between the extension's offsets and findings and VS Code's types.
import * as vscode from 'vscode';
import { Finding } from './findings';

const SEVERITY: Record<Finding['severity'], vscode.DiagnosticSeverity> = {
  error: vscode.DiagnosticSeverity.Error,
  warning: vscode.DiagnosticSeverity.Warning,
  information: vscode.DiagnosticSeverity.Information,
  hint: vscode.DiagnosticSeverity.Hint,
};

export function toDiagnostics(document: vscode.TextDocument, findings: Finding[]): vscode.Diagnostic[] {
  return findings.map((f) => {
    const d = new vscode.Diagnostic(range(document, f.start, f.end), f.message, SEVERITY[f.severity]);
    d.source = 'ROME VI';
    d.code = f.code;
    if (f.unnecessary) d.tags = [vscode.DiagnosticTag.Unnecessary];
    return d;
  });
}

export function range(document: vscode.TextDocument, start: number, end: number): vscode.Range {
  return new vscode.Range(document.positionAt(start), document.positionAt(end));
}

export function markdown(text: string): vscode.MarkdownString {
  const md = new vscode.MarkdownString(text);
  md.isTrusted = false;
  return md;
}

/** The settings that say where documentation lives. */
export function docUrls(): { native: string; reference: string } {
  const config = vscode.workspace.getConfiguration('romevi');
  return {
    native: config.get<string>('docs.nativeUrl') || 'https://docs.romevi.net/natives/{name}',
    reference: config.get<string>('docs.referenceUrl') || 'https://docs.romevi.net/reference/{kind}/{name}',
  };
}

/** Runs `fn` for a document at most every `ms` while it is being typed in. */
export class Debouncer {
  private readonly timers = new Map<string, ReturnType<typeof setTimeout>>();
  constructor(private readonly ms: number) {}
  run(key: string, fn: () => void): void {
    const old = this.timers.get(key);
    if (old) clearTimeout(old);
    this.timers.set(key, setTimeout(() => {
      this.timers.delete(key);
      fn();
    }, this.ms));
  }
  dispose(): void {
    for (const t of this.timers.values()) clearTimeout(t);
    this.timers.clear();
  }
}
