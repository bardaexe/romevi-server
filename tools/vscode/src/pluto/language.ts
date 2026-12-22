// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Pluto's indentation rules for language `lua` in a ROME VI workspace, so a line after `class`,
// `enum` or `switch` is indented: the two patterns of Pluto's own language-config.json (MIT,
// syntaxes/pluto/, pinned unmodified), read from the shipped copy.
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { indentationPatterns } from './indentation';

/** Sets the patterns for language `lua`; disposing the result takes them back. */
export function setPlutoIndentation(context: vscode.ExtensionContext): vscode.Disposable {
  const file = path.join(context.extensionPath, 'syntaxes', 'pluto', 'language-config.json');
  const patterns = indentationPatterns(fs.readFileSync(file, 'utf8'));
  return vscode.languages.setLanguageConfiguration('lua', {
    indentationRules: {
      increaseIndentPattern: new RegExp(patterns.increaseIndentPattern),
      decreaseIndentPattern: new RegExp(patterns.decreaseIndentPattern),
    },
  });
}
