// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Where the reference comes from: the copy of docs/api shipped in the extension, or one
// regenerated from a romevi-server checkout ("ROME VI: Regenerate Definitions").
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { Reference, parseApi } from './api';

export const LUA_FILES = ['server.lua', 'ingame.lua', 'natives.lua'];
/** What Pluto adds to Lua's library; definitions made before Pluto have no such file. */
const PLUTO_FILE = 'pluto.lua';

const REGENERATED = 'romevi.definitions.regenerated';

export class Definitions {
  private current?: Reference;
  private readonly changed = new vscode.EventEmitter<Reference>();
  readonly onDidChange = this.changed.event;

  constructor(private readonly context: vscode.ExtensionContext) {}

  /** The docs/api folder in use. */
  get folder(): string {
    if (this.context.globalState.get<boolean>(REGENERATED) && fs.existsSync(path.join(this.regeneratedFolder, 'romevi-api.json'))) {
      return this.regeneratedFolder;
    }
    return this.bundledFolder;
  }

  get bundledFolder(): string {
    return path.join(this.context.extensionPath, 'data', 'api');
  }

  get regeneratedFolder(): string {
    return path.join(this.context.globalStorageUri.fsPath, 'api');
  }

  get isRegenerated(): boolean {
    return this.folder === this.regeneratedFolder;
  }

  get reference(): Reference {
    if (!this.current) {
      const file = path.join(this.folder, 'romevi-api.json');
      this.current = parseApi(fs.readFileSync(file, 'utf8'));
    }
    return this.current;
  }

  /** The generated LuaLS definition files, by name. */
  luaSources(): Record<string, string> {
    const sources: Record<string, string> = {};
    for (const name of LUA_FILES) sources[name] = fs.readFileSync(path.join(this.folder, 'lua', name), 'utf8');
    const pluto = path.join(this.folder, 'lua', PLUTO_FILE);
    if (fs.existsSync(pluto)) sources[PLUTO_FILE] = fs.readFileSync(pluto, 'utf8');
    return sources;
  }

  /** Uses docs/api copied from a checkout: every file of `source` replaces the regenerated copy. */
  async useRegenerated(source: string): Promise<void> {
    const target = this.regeneratedFolder;
    // Read it first: a broken file must not replace a working one.
    parseApi(fs.readFileSync(path.join(source, 'romevi-api.json'), 'utf8'));
    fs.rmSync(target, { recursive: true, force: true });
    fs.mkdirSync(target, { recursive: true });
    fs.cpSync(source, target, { recursive: true });
    await this.context.globalState.update(REGENERATED, true);
    this.reload();
  }

  async useBundled(): Promise<void> {
    await this.context.globalState.update(REGENERATED, false);
    this.reload();
  }

  private reload(): void {
    this.current = undefined;
    this.changed.fire(this.reference);
  }
}
