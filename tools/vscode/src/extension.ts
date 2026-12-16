// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// ROME VI for VS Code: resources' Lua through LuaLS, manifest.lua and server.cfg checks,
// natives, snippets and commands, all from docs/api (romevi-api.json).
import * as vscode from 'vscode';
import { registerCommands } from './commands';
import { Definitions } from './data';
import { LuaSetup } from './luals/setup';
import { CfgFeatures } from './providers/cfg';
import { LuaFeatures } from './providers/lua';
import { ManifestFeatures } from './providers/manifest';
import { Resources } from './resources';
import { docUrls } from './vscodeUtil';

export interface RomeviApi {
  definitions: Definitions;
  luals: LuaSetup;
}

export function activate(context: vscode.ExtensionContext): RomeviApi {
  const output = vscode.window.createOutputChannel('ROME VI');
  context.subscriptions.push(output);
  const definitions = new Definitions(context);
  const luals = new LuaSetup(context, definitions, () => docUrls().native);
  const resources = new Resources();
  registerCommands(context, definitions, luals, output);
  context.subscriptions.push(
    new ManifestFeatures(definitions),
    new CfgFeatures(definitions),
    new LuaFeatures(definitions, resources, luals),
    definitions.onDidChange(() => luals.writeFiles()),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('romevi.docs.nativeUrl')) luals.writeFiles();
    }),
  );
  // Lua IntelliSense: only where there are resources.
  void vscode.workspace.findFiles('**/manifest.lua', '**/node_modules/**', 1).then((found) => {
    if (found.length) return luals.offer();
    return undefined;
  }).then(undefined, (error: Error) => output.appendLine(`Lua setup: ${error.message}`));
  return { definitions, luals };
}

export function deactivate(): void {
  // Everything is in the context's subscriptions.
}
