// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Which resource a file is in and what its manifest (manifest.pluto or manifest.lua) makes of it, read from disk (or from the
// open editor) and kept until the manifest changes.
import * as fs from 'fs';
import * as path from 'path';
import * as vscode from 'vscode';
import { isManifestName, manifestOf, resourceFolderOf } from './folders';
import { ManifestLists, ScriptKind, manifestLists, parseManifest, scriptKind } from './manifest/parse';

interface Cached {
  text: string;
  lists: ManifestLists;
}

export class Resources {
  private readonly manifests = new Map<string, Cached>();

  /** The manifest of the resource folder `dir`, from an open editor if there is one. */
  lists(dir: string): ManifestLists | undefined {
    const found = manifestOf(dir);
    if (!found) return undefined;
    const file = found.file;
    const open = vscode.workspace.textDocuments.find((d) => d.uri.scheme === 'file' && samePath(d.uri.fsPath, file));
    let text: string;
    try {
      text = open ? open.getText() : fs.readFileSync(file, 'utf8');
    } catch {
      return undefined;
    }
    const cached = this.manifests.get(file);
    if (cached && cached.text === text) return cached.lists;
    const lists = manifestLists(parseManifest(text));
    this.manifests.set(file, { text, lists });
    return lists;
  }

  /** Whether the resource a file is in has `compatible_mode 'on'` (a manifest always is read so). */
  compatibleOf(uri: vscode.Uri): boolean {
    if (uri.scheme !== 'file') return false;
    if (isManifestName(path.basename(uri.fsPath))) return true;
    const dir = resourceFolderOf(uri.fsPath);
    return dir ? (this.lists(dir)?.compatibleMode ?? false) : false;
  }

  /** What a script is: one of the resource's scripts, a manifest, or another file. */
  kindOf(uri: vscode.Uri): ScriptKind {
    if (uri.scheme !== 'file') return 'other';
    const file = uri.fsPath;
    if (isManifestName(path.basename(file))) return 'manifest';
    const dir = resourceFolderOf(file);
    if (!dir) return 'other';
    const lists = this.lists(dir);
    if (!lists) return 'other';
    return scriptKind(lists, path.relative(dir, file).replace(/\\/g, '/'), process.platform === 'win32');
  }
}

function samePath(a: string, b: string): boolean {
  return process.platform === 'win32' ? a.toLowerCase() === b.toLowerCase() : a === b;
}
