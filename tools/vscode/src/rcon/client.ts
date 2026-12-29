// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// A connection to a server's console over RCON. Without VS Code, so the tests use it too.
import * as tls from 'tls';
import {
  Answer, Lines, LogLines, Said, ServerResource, ServerStatus, SignInError, parseAddress, prove, proven, refusalText,
} from './protocol';

/** How long the connection and the sign-in may take. */
const SIGN_IN_MS = 20_000;
/** How long an answer may take: the server itself gives up on its resources before. */
const ANSWER_MS = 60_000;

export type Deed = 'start' | 'stop' | 'restart' | 'ensure';

export interface Handlers {
  /** The server's log, while it is followed. */
  log?(lines: LogLines): void;
  /** The connection ended, by either side, with why when it is known. */
  closed?(why?: string): void;
}

interface Waiting {
  resolve(said: Said): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
}

export class RconClient {
  private readonly waiting = new Map<number, Waiting>();
  private nextId = 1;
  private ended = false;
  private why?: string;

  private constructor(private readonly socket: tls.TLSSocket, readonly server: string, private readonly handlers: Handlers) {}

  /** Signs in at `address` with `password`; rejects with a {@link SignInError}. */
  static connect(address: string, password: string, name: string, handlers: Handlers = {}): Promise<RconClient> {
    const to = parseAddress(address);
    if (!to) return Promise.reject(new SignInError(`\`${address}\` is no address with a port, such as 127.0.0.1:46061.`));
    return new Promise((resolve, reject) => {
      // The certificate is one the server made for itself: what proves the server is not that,
      // but that it knows the password over this very certificate (`proven`).
      const socket = tls.connect({ ...to, rejectUnauthorized: false, minVersion: 'TLSv1.3' });
      const lines = new Lines();
      let client: RconClient | undefined;
      let owed: Buffer | undefined;
      let greeted = false;
      const fail = (error: SignInError) => {
        clearTimeout(timer);
        socket.destroy();
        reject(error);
      };
      const timer = setTimeout(() => fail(new SignInError(`Nothing at ${address} signed in as a ROME VI server does.`)), SIGN_IN_MS);
      const signIn = async (said: Said): Promise<void> => {
        if (said.t === 'refused') return fail(new SignInError(refusalText(said), said.why));
        if (said.t === 'hello' && !greeted) {
          greeted = true;
          const proof = await prove(said, password, socket.getPeerCertificate().raw, name);
          owed = proof.owed;
          socket.write(`${JSON.stringify(proof.login)}\n`);
          return;
        }
        if (said.t !== 'welcome' || !owed || !proven(said.proof, owed)) {
          return fail(new SignInError(`What answers at ${address} does not know the password: it is not your server, or something is between you and it.`));
        }
        clearTimeout(timer);
        client = new RconClient(socket, String(said.server), handlers);
        resolve(client);
      };
      socket.setNoDelay(true);
      socket.on('data', (piece: Buffer) => {
        try {
          for (const said of lines.take(piece)) {
            if (client) client.heard(said);
            else signIn(said).catch((error: Error) => fail(error instanceof SignInError ? error : new SignInError(error.message)));
          }
        } catch {
          if (client) client.end('The server said something that is no RCON.');
          else fail(new SignInError(`What answers at ${address} is no ROME VI server.`));
        }
      });
      socket.on('error', (error: NodeJS.ErrnoException) => {
        if (client) client.end(error.message);
        else fail(new SignInError(connectError(address, error)));
      });
      socket.on('close', () => {
        if (client) client.end();
        else fail(new SignInError(`${address} closed the connection.`));
      });
    });
  }

  get open(): boolean {
    return !this.ended;
  }

  /** Runs a line as the server's console does. */
  run(line: string): Promise<Answer> {
    return this.ask({ t: 'run', line }) as Promise<Answer>;
  }

  /** Starts, stops, restarts or ensures one resource. */
  resource(deed: Deed, name: string): Promise<Answer> {
    return this.ask({ t: 'resource', do: deed, name }) as Promise<Answer>;
  }

  async resources(): Promise<ServerResource[]> {
    const said = await this.ask({ t: 'resources' });
    return said.t === 'resources' ? said.resources : [];
  }

  async status(): Promise<ServerStatus | undefined> {
    const said = await this.ask({ t: 'status' });
    return said.t === 'status' ? said : undefined;
  }

  /** Has the server send its log's lines from now on, those it still keeps first. */
  followLog(on: boolean): Promise<Answer> {
    return this.ask({ t: 'log', on }) as Promise<Answer>;
  }

  /** Signs out. */
  close(): void {
    if (this.ended) return;
    this.socket.end(`${JSON.stringify({ t: 'bye' })}\n`);
    this.end();
  }

  private ask(request: object): Promise<Said> {
    if (this.ended) return Promise.reject(new Error('Not signed in to the server.'));
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.waiting.delete(id);
        reject(new Error('The server did not answer in time.'));
      }, ANSWER_MS);
      this.waiting.set(id, { resolve, reject, timer });
      this.socket.write(`${JSON.stringify({ ...request, id })}\n`);
    });
  }

  private heard(said: Said): void {
    if (said.t === 'log') return this.handlers.log?.(said);
    if (said.t === 'refused') {
      this.why = refusalText(said);
      return;
    }
    if (!('id' in said)) return;
    const waiting = this.waiting.get(said.id);
    if (!waiting) return;
    this.waiting.delete(said.id);
    clearTimeout(waiting.timer);
    waiting.resolve(said);
  }

  private end(why?: string): void {
    if (this.ended) return;
    this.ended = true;
    const reason = why ?? this.why;
    if (!this.socket.writableEnded) this.socket.destroy();
    for (const { reject, timer } of this.waiting.values()) {
      clearTimeout(timer);
      reject(new Error(reason ?? 'The connection to the server ended.'));
    }
    this.waiting.clear();
    this.handlers.closed?.(reason);
  }
}

/** What a failed connection means, for the user. */
function connectError(address: string, error: NodeJS.ErrnoException): string {
  if (error.code === 'ECONNREFUSED') {
    return `Nothing listens at ${address}. The server opens RCON when \`password\` under \`[rcon]\` is set in secrets.toml and it was restarted.`;
  }
  return `${address} cannot be reached: ${error.message}`;
}
