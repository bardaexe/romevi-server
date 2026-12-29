// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The server's console in the editor, over RCON: signing in, commands, the server's log, and the
// restart of a resource when one of its files is saved.
//
// The password is only ever in VS Code's SecretStorage, one for each address. The address is a
// setting of the machine, so that no workspace can send a sign-in somewhere else, and in an
// untrusted workspace nothing here connects.
import * as path from 'path';
import * as vscode from 'vscode';
import { MANIFEST_NAME, resourceFolderOf } from '../folders';
import { Debouncer } from '../vscodeUtil';
import { Deed, RconClient } from './client';
import { Answer, DEFAULT_ADDRESS, LogLines, SignInError, parseAddress } from './protocol';
import { planFor, resourceToRestart } from './restart';

const SECRET = 'romevi.rcon.password:';
/** What the server's log calls this tool. */
const NAME = 'VS Code';
const SIGN_IN = 'Sign In';
/** Files saved together restart their resource once. */
const TOGETHER_MS = 400;
/** The context the menus go by. */
const SIGNED_IN = 'romevi.rcon.signedIn';

export class ServerConsole implements vscode.Disposable {
  private readonly disposables: vscode.Disposable[] = [];
  private readonly output = vscode.window.createOutputChannel('ROME VI Server', 'log');
  private readonly status = vscode.window.createStatusBarItem('romevi.server', vscode.StatusBarAlignment.Left);
  private readonly saves = new Debouncer(TOGETHER_MS);
  /** Documents saved by hand; the editor's own saves while one types restart nothing. */
  private readonly byHand = new Set<string>();
  private client?: RconClient;
  private connecting?: Promise<RconClient | undefined>;

  constructor(private readonly secrets: vscode.SecretStorage) {
    const d = this.disposables;
    const register = (id: string, fn: (...args: unknown[]) => unknown) =>
      d.push(vscode.commands.registerCommand(id, (...args: unknown[]) => (this.mayConnect(true) ? fn(...args) : undefined)));
    register('romevi.rcon.signIn', () => this.signIn());
    register('romevi.rcon.signOut', () => this.signOut());
    register('romevi.rcon.run', () => this.runLine());
    register('romevi.rcon.restartResource', (uri) => this.restartOf(uri instanceof vscode.Uri ? uri : vscode.window.activeTextEditor?.document.uri));
    register('romevi.rcon.showLog', () => this.showLog());
    d.push(this.output, this.status, this.saves);
    d.push(vscode.workspace.onWillSaveTextDocument((e) => {
      if (e.reason === vscode.TextDocumentSaveReason.Manual) this.byHand.add(e.document.uri.toString());
    }));
    d.push(vscode.workspace.onDidSaveTextDocument((doc) => this.saved(doc)));
    d.push(vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('romevi.rcon.address')) this.client?.close();
      this.show();
    }));
    this.status.command = 'romevi.rcon.run';
    this.show();
  }

  private get address(): string {
    return vscode.workspace.getConfiguration('romevi').get<string>('rcon.address')?.trim() || DEFAULT_ADDRESS;
  }

  private get restartsOnSave(): boolean {
    return vscode.workspace.isTrusted && vscode.workspace.getConfiguration('romevi').get<boolean>('rcon.restartOnSave', false);
  }

  private mayConnect(say: boolean): boolean {
    if (vscode.workspace.isTrusted) return true;
    if (say) void vscode.window.showWarningMessage('ROME VI: the server\'s console is off in an untrusted workspace. Trust the workspace to use it.');
    return false;
  }

  /** Asks for the password and signs in; a right one is kept for this address. */
  private async signIn(): Promise<RconClient | undefined> {
    const address = this.address;
    if (!parseAddress(address)) {
      void vscode.window.showErrorMessage(`ROME VI: \`${address}\` (romevi.rcon.address) is no address with a port, such as ${DEFAULT_ADDRESS}.`);
      return undefined;
    }
    const password = await vscode.window.showInputBox({
      title: `ROME VI: Sign In to ${address}`,
      prompt: 'The RCON password of the server: `password` under `[rcon]` in its secrets.toml. It is kept in VS Code\'s secret storage.',
      password: true,
      ignoreFocusOut: true,
    });
    if (!password) return undefined;
    this.client?.close();
    const client = await this.connect(address, password);
    if (client) await this.secrets.store(SECRET + address, password);
    return client;
  }

  /** Ends the connection and forgets the password. */
  private async signOut(): Promise<void> {
    this.client?.close();
    await this.secrets.delete(SECRET + this.address);
    void vscode.window.showInformationMessage(`ROME VI: signed out of ${this.address}. The password is forgotten.`);
  }

  /** The connection: the open one, or a new one with the password kept. `ask`: sign in when there is none. */
  private async connected(ask: boolean): Promise<RconClient | undefined> {
    if (this.client?.open) return this.client;
    // Several at once wait for the same sign-in.
    this.connecting ??= this.reconnect(ask).finally(() => (this.connecting = undefined));
    return this.connecting;
  }

  private async reconnect(ask: boolean): Promise<RconClient | undefined> {
    const address = this.address;
    const kept = await this.secrets.get(SECRET + address);
    if (kept) return this.connect(address, kept);
    if (ask) return this.signIn();
    void this.offerSignIn(`sign in to ${address} so that saving can restart resources.`);
    return undefined;
  }

  private async connect(address: string, password: string): Promise<RconClient | undefined> {
    const signing = { location: vscode.ProgressLocation.Window, title: `ROME VI: signing in to ${address}` };
    try {
      const client: RconClient = await vscode.window.withProgress(signing, () =>
        RconClient.connect(address, password, NAME, {
          log: (lines) => this.log(lines),
          closed: (why) => this.closed(why),
        }),
      );
      this.client = client;
      // The server sends the lines it still keeps anew.
      this.output.clear();
      this.output.appendLine(`Signed in to ${client.server} at ${address}.`);
      this.show();
      void client.followLog(true).catch(() => undefined);
      return client;
    } catch (error) {
      const wrong = error instanceof SignInError && error.why === 'password';
      // Kept, a password that is no longer right would use up the tries at every save.
      if (wrong) await this.secrets.delete(SECRET + address);
      if (wrong) void this.offerSignIn((error as Error).message);
      else void vscode.window.showErrorMessage(`ROME VI: ${(error as Error).message}`);
      return undefined;
    }
  }

  private async offerSignIn(message: string): Promise<void> {
    const chosen = await vscode.window.showWarningMessage(`ROME VI: ${message}`, SIGN_IN);
    if (chosen === SIGN_IN) await this.signIn();
  }

  private closed(why?: string): void {
    this.client = undefined;
    this.output.appendLine(why ? `The connection ended: ${why}` : 'The connection ended.');
    this.show();
  }

  private log({ missed, entries }: LogLines): void {
    if (missed) this.output.appendLine(`... ${missed} lines left out`);
    for (const { at, topic, level, message } of entries) {
      const time = new Date(at).toLocaleTimeString([], { hour12: false });
      this.output.appendLine(`${time}  ${topic.padEnd(8)}  ${level === 'info' ? '' : `${level}: `}${message}`);
    }
  }

  private async showLog(): Promise<void> {
    if (await this.connected(true)) this.output.show(true);
  }

  private async runLine(): Promise<void> {
    if (!(await this.connected(true))) return;
    const line = await vscode.window.showInputBox({ title: `ROME VI: Run on ${this.address}`, prompt: 'A command of the server\'s console', placeHolder: 'status' });
    // The connection may have ended while the line was typed.
    const client = line?.trim() ? await this.connected(true) : undefined;
    if (!client || !line) return;
    this.output.show(true);
    this.output.appendLine(`> ${line}`);
    await this.answered(client.run(line));
  }

  /** Writes an answer into the output; what failed is undefined. */
  private async answered(asked: Promise<Answer>): Promise<Answer | undefined> {
    try {
      const answer = await asked;
      for (const line of answer.lines) this.output.appendLine(line);
      return answer;
    } catch (error) {
      this.output.appendLine((error as Error).message);
      return undefined;
    }
  }

  private async restartOf(uri: vscode.Uri | undefined): Promise<void> {
    // The resource's folder itself, clicked in the Explorer, counts too.
    const folder = uri?.scheme === 'file' ? resourceFolderOf(uri.fsPath) ?? resourceFolderOf(path.join(uri.fsPath, MANIFEST_NAME)) : undefined;
    if (!folder) {
      void vscode.window.showWarningMessage('ROME VI: open a file of a resource first.');
      return;
    }
    const client = await this.connected(true);
    if (client) await this.act(client, 'ensure', path.basename(folder));
  }

  private saved(document: vscode.TextDocument): void {
    const manual = this.byHand.delete(document.uri.toString());
    if (!manual || document.uri.scheme !== 'file' || !this.restartsOnSave) return;
    const name = resourceToRestart(document.uri.fsPath);
    if (name) this.saves.run(name, () => void this.restartSaved(name, document));
  }

  private async restartSaved(name: string, document: vscode.TextDocument): Promise<void> {
    // A script with a mistake in it would only take the running one down.
    const broken = vscode.languages.getDiagnostics(document.uri).some((d) => d.severity === vscode.DiagnosticSeverity.Error && d.source?.startsWith('ROME VI'));
    if (broken) return this.say(`$(error) ${name} not restarted: the file has errors`);
    const client = await this.connected(false);
    if (!client) return;
    try {
      const plan = planFor(name, await client.resources());
      if ('leave' in plan) return this.say(`$(info) ${plan.leave}`);
      await this.act(client, 'restart', name);
    } catch (error) {
      this.output.appendLine((error as Error).message);
    }
  }

  private async act(client: RconClient, deed: Deed, name: string): Promise<void> {
    this.output.appendLine(`> ${deed} ${name}`);
    const answer = await this.answered(client.resource(deed, name));
    if (answer?.ok) return this.say(`$(check) ${name} restarted`);
    const show = 'Show Output';
    const chosen = await vscode.window.showErrorMessage(`ROME VI: ${name} did not restart. ${answer?.lines.at(-1) ?? ''}`, show);
    if (chosen === show) this.output.show(true);
  }

  /** A word in the status bar, gone by itself. */
  private say(text: string): void {
    vscode.window.setStatusBarMessage(text, 5000);
  }

  private show(): void {
    const client = this.client;
    void vscode.commands.executeCommand('setContext', SIGNED_IN, client !== undefined);
    if (!client) return this.status.hide();
    this.status.text = `$(server) ${client.server.replace(/\$\(/g, '$ (')}`;
    this.status.tooltip = `Signed in to the console of ${this.address}. Click to run a command.${this.restartsOnSave ? ' Saving a file restarts its resource.' : ''}`;
    this.status.show();
  }

  dispose(): void {
    this.client?.close();
    for (const d of this.disposables) d.dispose();
  }
}
