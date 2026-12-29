// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// What a tool and the server say to each other over RCON: one JSON object a line, and the proofs
// that both know the password. The password itself is never sent, and the proofs hold for one
// connection only: they are over both sides' random numbers and the server's certificate.
import { createHash, createHmac, pbkdf2, randomBytes, timingSafeEqual } from 'crypto';
import { promisify } from 'util';

/** The version of the protocol this extension speaks. */
export const PROTOCOL = 1;
/** Where a server listens when its server.toml says nothing else. */
export const DEFAULT_ADDRESS = '127.0.0.1:46061';

const KEY_BYTES = 32;
const NONCE_BYTES = 32;
/** What a server may ask to draw the key with. Fewer rounds would make a stolen proof cheap to
 * guess from; many more would only keep this editor busy. */
const FEWEST_ROUNDS = 600_000;
const MOST_ROUNDS = 10_000_000;
/** The longest line taken from a server. */
const LONGEST_LINE = 16 * 1024 * 1024;

const CLIENT_SAYS = 'romevi-rcon-1 client';
const SERVER_SAYS = 'romevi-rcon-1 server';

const draw = promisify(pbkdf2);

export interface Hello {
  t: 'hello';
  v: number;
  salt: string;
  rounds: number;
  nonce: string;
}

export interface Welcome {
  t: 'welcome';
  proof: string;
  server: string;
  protocol: string;
  seconds: number;
}

export type Refusal = 'password' | 'locked' | 'busy' | 'form' | 'late';

export interface Refused {
  t: 'refused';
  why: Refusal;
  retry?: number;
}

export interface Answer {
  t: 'answer';
  id: number;
  ok: boolean;
  lines: string[];
  closes: boolean;
}

export interface ServerResource {
  name: string;
  category: string | null;
  state: string;
  why: string | null;
  script_time: number | null;
}

export interface ServerStatus {
  t: 'status';
  id: number;
  name: string;
  players: number;
  slots: number;
  protocol: string;
  uptime: number;
}

export interface LogEntry {
  number: number;
  at: number;
  level: string;
  topic: string;
  message: string;
}

export interface LogLines {
  t: 'log';
  missed: number;
  entries: LogEntry[];
}

export type Said = Hello | Welcome | Refused | Answer | { t: 'resources'; id: number; resources: ServerResource[] } | ServerStatus | LogLines;

/** A sign-in that could not be made, with a message for the user. */
export class SignInError extends Error {
  constructor(message: string, readonly why?: Refusal) {
    super(message);
  }
}

/** Host and port of `text` (`127.0.0.1:46061`, `[::1]:46061`, `example.com:46061`), or undefined. */
export function parseAddress(text: string): { host: string; port: number } | undefined {
  const found = /^(?:\[([0-9a-fA-F:.]+)\]|([^\s:[\]/@]+)):(\d{1,5})$/.exec(text.trim());
  if (!found) return undefined;
  const port = Number(found[3]);
  if (port < 1 || port > 65535) return undefined;
  return { host: (found[1] ?? found[2])!, port };
}

/** The answer to a server's hello, and the proof it owes in return. */
export async function prove(hello: Hello, password: string, certificate: Buffer, name: string): Promise<{ login: object; owed: Buffer }> {
  if (hello.v !== PROTOCOL) {
    throw new SignInError(`The server speaks version ${hello.v} of RCON and this extension version ${PROTOCOL}. Update the older one.`);
  }
  const salt = Buffer.from(String(hello.salt), 'base64');
  const serverNonce = Buffer.from(String(hello.nonce), 'base64');
  const rounds = hello.rounds;
  if (!Number.isInteger(rounds) || rounds < FEWEST_ROUNDS || rounds > MOST_ROUNDS || salt.length < 16 || serverNonce.length !== NONCE_BYTES) {
    throw new SignInError('What answers there does not sign in as a ROME VI server does. Nothing was sent to it.');
  }
  const key = await draw(password, salt, rounds, KEY_BYTES, 'sha256');
  const clientNonce = randomBytes(NONCE_BYTES);
  const { client, server } = proofs(key, clientNonce, serverNonce, createHash('sha256').update(certificate).digest());
  return { login: { t: 'login', nonce: clientNonce.toString('base64'), proof: client.toString('base64'), as: name }, owed: server };
}

/** Both sides' proofs that they have `key`, over the random numbers and the certificate's hash. */
export function proofs(key: Buffer, clientNonce: Buffer, serverNonce: Buffer, certificate: Buffer): { client: Buffer; server: Buffer } {
  const proof = (says: string) => createHmac('sha256', key).update(says).update(clientNonce).update(serverNonce).update(certificate).digest();
  return { client: proof(CLIENT_SAYS), server: proof(SERVER_SAYS) };
}

/** Whether the server's `proof` is the one `owed`: it knows the password, and nobody is between. */
export function proven(proof: unknown, owed: Buffer): boolean {
  const given = Buffer.from(String(proof), 'base64');
  return given.length === owed.length && timingSafeEqual(given, owed);
}

/** What a refusal means, for the user. */
export function refusalText(refused: Refused): string {
  switch (refused.why) {
    case 'password':
      return 'That is not the server\'s RCON password.';
    case 'locked': {
      const minutes = Math.max(1, Math.ceil((refused.retry ?? 0) / 60));
      return `Too many wrong passwords from this address. The server takes the next one in ${minutes} minute${minutes === 1 ? '' : 's'}.`;
    }
    case 'busy':
      return 'Too many tools are signed in to the server.';
    case 'late':
      return 'The server ended the sign-in: its time was over.';
    default:
      return 'The server did not understand this extension. Update the older of the two.';
  }
}

/** Cuts what arrives into lines, each one JSON object. */
export class Lines {
  private rest: Buffer = Buffer.alloc(0);

  /** The objects that are whole with `piece`; throws when it is no such thing. */
  take(piece: Buffer): Said[] {
    const said: Said[] = [];
    let data = this.rest.length ? Buffer.concat([this.rest, piece]) : piece;
    for (let end = data.indexOf(10); end >= 0; end = data.indexOf(10)) {
      const line: unknown = JSON.parse(data.subarray(0, end).toString('utf8'));
      if (typeof line !== 'object' || line === null || typeof (line as Said).t !== 'string') throw new Error('not a line of RCON');
      said.push(line as Said);
      data = data.subarray(end + 1);
    }
    if (data.length > LONGEST_LINE) throw new Error('a line without an end');
    this.rest = data;
    return said;
  }
}
