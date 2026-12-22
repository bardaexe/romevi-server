// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// IntelliSense for scripts through LuaLS (the sumneko.lua extension): the library and plugin
// are written to the extension's global storage, whose path does not change between versions
// (so LuaLS asks to trust the plugin once), and the workspace's settings point LuaLS at them
// and tell it what of Pluto it can read (settings.ts).
import * as crypto from 'crypto';
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { Definitions } from '../data';
import { buildLibrary } from './env';
import { BUILTIN, FILE_ASSOCIATIONS, RUNTIME_PATH, RUNTIME_VERSION_BEFORE, nonstandardSymbols, runtimeVersion, settingEnum } from './settings';

export const LUALS_ID = 'sumneko.lua';
/** Bumped when the library's shape changes, so an old one is rewritten. */
const LIBRARY_VERSION = '1';

export class LuaSetup {
  constructor(
    private readonly context: vscode.ExtensionContext,
    private readonly definitions: Definitions,
    private readonly nativeUrl: () => string,
  ) {}

  get root(): string {
    return path.join(this.context.globalStorageUri.fsPath, 'luals');
  }

  get libraryDir(): string {
    return path.join(this.root, 'library');
  }

  get pluginPath(): string {
    return path.join(this.root, 'plugin.lua');
  }

  /** Writes the library and plugin when what they are made from has changed. */
  writeFiles(): void {
    const sources = this.definitions.luaSources();
    const plugin = fs.readFileSync(path.join(this.context.extensionPath, 'luals', 'plugin.lua'), 'utf8');
    const hash = crypto.createHash('sha256');
    hash.update(LIBRARY_VERSION).update(this.nativeUrl()).update(plugin);
    for (const name of Object.keys(sources).sort()) hash.update(name).update(sources[name]!);
    const stamp = hash.digest('hex');
    const stampFile = path.join(this.root, 'stamp');
    if (readText(stampFile) === stamp && fs.existsSync(this.pluginPath)) return;
    fs.rmSync(this.libraryDir, { recursive: true, force: true });
    fs.mkdirSync(this.libraryDir, { recursive: true });
    for (const file of buildLibrary(sources, { nativeUrl: this.nativeUrl() })) {
      fs.writeFileSync(path.join(this.libraryDir, file.name), file.text);
    }
    if (readText(this.pluginPath) !== plugin) fs.writeFileSync(this.pluginPath, plugin);
    fs.writeFileSync(stampFile, stamp);
  }

  /** Whether LuaLS is installed. */
  get lualsInstalled(): boolean {
    return vscode.extensions.getExtension(LUALS_ID) !== undefined;
  }

  /** The installed LuaLS's package.json, to read what it knows. */
  private get lualsPackage(): unknown {
    return vscode.extensions.getExtension(LUALS_ID)?.packageJSON;
  }

  /** Whether the workspace lacks a setting this version writes (set up by an older one). */
  isOutdated(): boolean {
    const associations = vscode.workspace.getConfiguration('files').get<Record<string, string>>('associations') ?? {};
    const runtimePath = vscode.workspace.getConfiguration('Lua').get<string[]>('runtime.path') ?? [];
    return associations['*.pluto'] !== 'lua' || !runtimePath.includes(RUNTIME_PATH[0]!);
  }

  /** Whether this workspace's LuaLS settings use the library and plugin. */
  isConfigured(scope?: vscode.ConfigurationScope): boolean {
    const lua = vscode.workspace.getConfiguration('Lua', scope);
    const library = lua.get<string[]>('workspace.library') ?? [];
    const plugin = lua.get<string | string[]>('runtime.plugin');
    const plugins = Array.isArray(plugin) ? plugin : plugin ? [plugin] : [];
    return library.some((p) => samePath(p, this.libraryDir)) && plugins.some((p) => samePath(p, this.pluginPath));
  }

  /** Whether LuaLS gives this workspace the ROME VI globals (so the extension need not). */
  get active(): boolean {
    return this.lualsInstalled && this.isConfigured();
  }

  /**
   * Points the workspace's LuaLS settings at the library and plugin. Another plugin the
   * workspace already has is kept: LuaLS runs both.
   */
  async configure(): Promise<void> {
    const lua = vscode.workspace.getConfiguration('Lua');
    const target = vscode.ConfigurationTarget.Workspace;
    const library = (lua.inspect<string[]>('workspace.library')?.workspaceValue ?? []).filter((p) => !isOurs(p, this.root));
    await lua.update('workspace.library', [...library, this.libraryDir], target);
    const current = lua.inspect<string | string[]>('runtime.plugin')?.workspaceValue;
    const others = (Array.isArray(current) ? current : current ? [current] : []).filter((p) => !isOurs(p, this.root));
    await lua.update('runtime.plugin', others.length ? [...others, this.pluginPath] : this.pluginPath, target);
    await this.configurePluto(lua, target);
  }

  /** What of Pluto LuaLS can read: its version, its symbols, `require` of .pluto, no io/debug/package. */
  private async configurePluto(lua: vscode.WorkspaceConfiguration, target: vscode.ConfigurationTarget): Promise<void> {
    const known = this.lualsPackage;
    // A version this extension wrote before (5.4) is raised; one the workspace chose is kept.
    const version = lua.inspect<string>('runtime.version')?.workspaceValue;
    if (!version || version === RUNTIME_VERSION_BEFORE) {
      await lua.update('runtime.version', runtimeVersion(settingEnum(known, 'Lua.runtime.version')), target);
    }
    const symbols = lua.inspect<string[]>('runtime.nonstandardSymbol')?.workspaceValue ?? [];
    const pluto = nonstandardSymbols(settingEnum(known, 'Lua.runtime.nonstandardSymbol', true));
    await lua.update('runtime.nonstandardSymbol', [...new Set([...symbols, ...pluto])], target);
    const paths = lua.inspect<string[]>('runtime.path')?.workspaceValue ?? [];
    await lua.update('runtime.path', [...RUNTIME_PATH, ...paths.filter((p) => !RUNTIME_PATH.includes(p))], target);
    const builtin = lua.inspect<Record<string, string>>('runtime.builtin')?.workspaceValue ?? {};
    await lua.update('runtime.builtin', { ...builtin, ...BUILTIN }, target);
    const files = vscode.workspace.getConfiguration('files');
    const associations = files.inspect<Record<string, string>>('associations')?.workspaceValue ?? {};
    await files.update('associations', { ...associations, ...FILE_ASSOCIATIONS }, target);
  }

  /** Takes the library and plugin out of the workspace's settings. */
  async unconfigure(): Promise<void> {
    const lua = vscode.workspace.getConfiguration('Lua');
    const target = vscode.ConfigurationTarget.Workspace;
    const library = lua.inspect<string[]>('workspace.library')?.workspaceValue;
    if (library) await lua.update('workspace.library', library.filter((p) => !isOurs(p, this.root)), target);
    const current = lua.inspect<string | string[]>('runtime.plugin')?.workspaceValue;
    if (current) {
      const others = (Array.isArray(current) ? current : [current]).filter((p) => !isOurs(p, this.root));
      await lua.update('runtime.plugin', others.length === 0 ? undefined : others.length === 1 ? others[0] : others, target);
    }
  }

  /**
   * Offers what is missing: LuaLS itself, then the workspace's settings. `romevi.lua.setup`
   * says whether to ask, do it without asking, or leave LuaLS alone.
   */
  async offer(force = false): Promise<void> {
    const mode = vscode.workspace.getConfiguration('romevi').get<string>('lua.setup', 'ask');
    if (mode === 'never' && !force) return;
    if (!vscode.workspace.workspaceFolders?.length) return;
    this.writeFiles();
    if (!this.lualsInstalled) {
      const declined = this.context.globalState.get<boolean>('romevi.luals.declined');
      if (declined && !force) return;
      const install = 'Install Lua extension';
      const answer = await vscode.window.showInformationMessage(
        "ROME VI's Lua completion, hover and signatures come from the Lua extension (sumneko.lua, the Lua language server). Install it?",
        install,
        'Not now',
      );
      if (answer === install) {
        await vscode.commands.executeCommand('workbench.extensions.installExtension', LUALS_ID);
      } else {
        await this.context.globalState.update('romevi.luals.declined', true);
        return;
      }
    }
    if (this.isConfigured()) {
      // Set up by an older version: the settings for Pluto are added without asking again.
      if (this.isOutdated()) await this.configure();
      return;
    }
    if (mode === 'always') {
      await this.configure();
      return;
    }
    if (this.context.workspaceState.get<boolean>('romevi.luals.notHere') && !force) return;
    const yes = 'Set up';
    const answer = await vscode.window.showInformationMessage(
      'Set up IntelliSense for ROME VI scripts (Pluto, in .pluto and .lua files) in this workspace? Server scripts get the server\'s globals, in-game function bodies get the game\'s. It writes the Lua.* settings (library, plugin, runtime) and opens .pluto files as Lua in the workspace settings; LuaLS asks once to trust the plugin.',
      yes,
      'Not in this workspace',
    );
    if (answer === yes) await this.configure();
    else if (answer) await this.context.workspaceState.update('romevi.luals.notHere', true);
  }
}

function readText(file: string): string | undefined {
  try {
    return fs.readFileSync(file, 'utf8');
  } catch {
    return undefined;
  }
}

function norm(p: string): string {
  const s = path.resolve(p).replace(/\\/g, '/').replace(/\/$/, '');
  return process.platform === 'win32' ? s.toLowerCase() : s;
}

function samePath(a: string, b: string): boolean {
  return norm(a) === norm(b);
}

/** A path of this extension's LuaLS files, this version's or an older one's. */
function isOurs(p: string, root: string): boolean {
  return norm(p).startsWith(norm(root)) || /romevi[^/\\]*[/\\]luals[/\\]/i.test(p);
}
