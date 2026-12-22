// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// A script checked by Pluto's own parser, as the server would compile it: its syntax errors
// and Pluto's warnings, by line and column. Compile only, never run: the compiler (npm libpluto
// 0.14.0) runs in a worker thread that is terminated after a time limit, and a script with a
// call made while compiling (`$io.contents(...)`, `$include`) is refused without compiling it,
// as the server refuses it. No VS Code here: providers/pluto.ts shows the problems.
import { Worker } from 'worker_threads';
import { CHUNK } from './chunk';
import { tokenize } from '../lua/tokens';
import type { CompileAnswer } from './worker';

/** The Pluto the check is made with, as its diagnostics name it. */
export const PLUTO_VERSION = '0.14.0';
export const SOURCE = `ROME VI (Pluto ${PLUTO_VERSION})`;

/** Put before line 1 of a script in compatible mode: Pluto's keywords become plain names. */
export const COMPATIBLE_PREFIX = 'pluto_use * = false ';

/** The largest script checked, in bytes: the server's own limit (MAX_SCRIPT in ingame/source.rs). */
export const MAX_SCRIPT_BYTES = 4 * 1024 * 1024;

/** How long one script may take to compile before the worker is stopped. */
export const COMPILE_TIME_LIMIT_MS = 3000;

export interface PlutoProblem {
  /** 0-based line, and 0-based columns in the line's text (UTF-16 units). */
  line: number;
  startColumn: number;
  endColumn: number;
  severity: 'error' | 'warning' | 'information';
  message: string;
  /** Pluto's name for a warning (`unused`, `var-shadow`), or ours. */
  code: string;
}

export interface CheckOptions {
  /** The resource's `compatible_mode 'on'`, or a manifest. */
  compatible: boolean;
}

/** Whether a file is one Pluto's check reads: a resource's scripts, and every .pluto file. */
export function isCheckedFile(file: string, inResource: boolean): boolean {
  return file.endsWith('.pluto') || (file.endsWith('.lua') && inResource);
}

/** Compiles texts in a worker thread, one at a time, each within the time limit. */
export class PlutoChecker {
  private worker: Worker | undefined;
  private next = 1;
  private queue: Promise<unknown> = Promise.resolve();

  constructor(
    private readonly workerFile: string,
    private readonly timeLimitMs = COMPILE_TIME_LIMIT_MS,
  ) {}

  /** The problems Pluto finds in `text`. A check that could not be made is one of them, never silence. */
  check(text: string, options: CheckOptions): Promise<PlutoProblem[]> {
    const run = this.queue.then(() => this.checkNow(text, options)).catch((error: Error) => [notChecked(error.message)]);
    this.queue = run;
    return run;
  }

  dispose(): void {
    void this.worker?.terminate();
    this.worker = undefined;
  }

  private async checkNow(text: string, options: CheckOptions): Promise<PlutoProblem[]> {
    if (Buffer.byteLength(text, 'utf8') > MAX_SCRIPT_BYTES) return [notChecked(`it is larger than ${MAX_SCRIPT_BYTES / 1024 / 1024} MiB`)];
    const refused = compileTimeCalls(text, options);
    if (refused.length) return refused;
    const prefix = options.compatible ? COMPATIBLE_PREFIX : '';
    const answer = await this.compile(prefix + text);
    if (answer === 'timeout') {
      return [{ line: 0, startColumn: 0, endColumn: 0, severity: 'information', code: 'time-limit', message: `Pluto's check of this file was stopped after ${this.timeLimitMs / 1000} seconds` }];
    }
    if (answer.failed !== undefined) {
      // What a failed compiler left behind is unknown: the next script gets a new one.
      this.dispose();
      return [notChecked(answer.failed)];
    }
    const lines = text.split('\n');
    const problems: PlutoProblem[] = [];
    if (answer.error) problems.push(problemOf(answer.error, 'error', lines, prefix.length));
    for (const warning of answer.warnings) problems.push(problemOf(warning, 'warning', lines, prefix.length));
    return problems;
  }

  private compile(text: string): Promise<CompileAnswer | 'timeout'> {
    const worker = (this.worker ??= new Worker(this.workerFile));
    const id = this.next++;
    return new Promise((resolve) => {
      const done = (answer: CompileAnswer | 'timeout') => {
        clearTimeout(timer);
        worker.off('message', onMessage);
        worker.off('error', onError);
        worker.off('exit', onExit);
        resolve(answer);
      };
      const onMessage = (answer: CompileAnswer) => {
        if (answer.id === id) done(answer);
      };
      const onError = (error: Error) => {
        this.worker = undefined;
        done({ id, warnings: [], failed: error.message });
      };
      const onExit = (code: number) => {
        this.worker = undefined;
        done({ id, warnings: [], failed: `the checker stopped with code ${code}` });
      };
      const timer = setTimeout(() => {
        void worker.terminate();
        this.worker = undefined;
        done('timeout');
      }, this.timeLimitMs);
      worker.on('message', onMessage);
      worker.on('error', onError);
      worker.on('exit', onExit);
      worker.postMessage({ id, text });
    });
  }
}

/** The problem that says a script was not checked, and why. */
function notChecked(why: string): PlutoProblem {
  return { line: 0, startColumn: 0, endColumn: 0, severity: 'warning', code: 'not-checked', message: `Pluto could not check this file: ${why}` };
}

/**
 * Calls made while compiling, which the check refuses without compiling (so nothing of the
 * script runs): `$name.function(...)` and `$name:method(...)`, and `$include`. ROME VI compiles
 * scripts with no library at all, so the server refuses them too.
 */
export function compileTimeCalls(text: string, options: CheckOptions): PlutoProblem[] {
  const tokens = tokenize(text, { compatible: options.compatible });
  const problems: PlutoProblem[] = [];
  const lineStarts = [0];
  for (let i = 0; i < text.length; i++) if (text[i] === '\n') lineStarts.push(i + 1);
  const at = (offset: number) => {
    let line = 0;
    while (line + 1 < lineStarts.length && lineStarts[line + 1]! <= offset) line++;
    return { line, column: offset - lineStarts[line]! };
  };
  for (let i = 0; i + 1 < tokens.length; i++) {
    const dollar = tokens[i]!;
    const name = tokens[i + 1]!;
    if (dollar.kind !== 'symbol' || dollar.value !== '$' || name.start !== dollar.end || name.kind !== 'name') continue;
    const member = tokens[i + 2]?.value === '.' || tokens[i + 2]?.value === ':';
    if (!member && name.value !== 'include') continue;
    const start = at(dollar.start);
    const end = member && tokens[i + 3] ? tokens[i + 3]!.end : name.end;
    const shown = text.slice(dollar.start, end);
    problems.push({
      line: start.line,
      startColumn: start.column,
      endColumn: start.column + (end - dollar.start),
      severity: 'error',
      code: 'compile-time-call',
      message: member
        ? `\`${shown}(...)\` would run while the script is compiled; ROME VI compiles scripts without any library, so the server refuses it (the file was not checked further)`
        : '`$include` reads a file while the script is compiled; ROME VI does not: use `require` (the file was not checked further)',
    });
  }
  return problems;
}

/**
 * One of Pluto's messages as a problem. Its first line is `script:<line>: <message>` (a warning
 * ends it with `[<name>]`); then the source line, a line of `^` under the place, with
 * `here: <what>` after it, and `+ note: <text>` lines.
 */
export function problemOf(text: string, severity: 'error' | 'warning', lines: string[], prefixLength: number): PlutoProblem {
  const [first = '', ...rest] = text.split('\n');
  const head = new RegExp(`^${CHUNK}:(\\d+): (.*)$`).exec(first);
  const lineNumber = head ? Number(head[1]) - 1 : 0;
  let message = head ? head[2]! : first;
  let code = severity === 'error' ? 'syntax' : 'warning';
  const named = /\s*\[([a-z0-9-]+)\]$/.exec(message);
  if (named) {
    code = named[1]!;
    message = message.slice(0, named.index);
  }
  const line = Math.min(Math.max(lineNumber, 0), Math.max(lines.length - 1, 0));
  const lineText = (lines[line] ?? '').replace(/\r$/, '');
  const shift = line === 0 ? prefixLength : 0;
  let startColumn = 0;
  let endColumn = lineText.length;
  const details: string[] = [];
  for (const extra of rest) {
    const caret = /^\s*\|\s?( *)(\^+)(?: here(?::\s*(.*))?)?$/.exec(extra);
    if (caret) {
      const startByte = caret[1]!.length - shift;
      const endByte = startByte + caret[2]!.length;
      startColumn = columnOf(lineText, Math.max(startByte, 0));
      endColumn = Math.max(columnOf(lineText, Math.max(endByte, 0)), startColumn);
      const here = caret[3]?.trim();
      if (here && !said(message, here)) details.push(here);
      continue;
    }
    const note = /^\s*\+ note:\s*(.*)$/.exec(extra);
    if (note) details.push(`note: ${note[1]}`);
  }
  return { line, startColumn, endColumn, severity, code, message: [message, ...details].join('\n') };
}

/** Whether `here` only says again what the message says ("unexpected symbol."). */
function said(message: string, here: string): boolean {
  return message.toLowerCase().includes(here.replace(/\.$/, '').toLowerCase());
}

/** The UTF-16 column of a byte offset in a line (Pluto counts bytes). */
function columnOf(line: string, byteOffset: number): number {
  const encoder = new TextEncoder();
  let bytes = 0;
  for (let i = 0; i < line.length; i++) {
    if (bytes >= byteOffset) return i;
    const code = line.codePointAt(i)!;
    bytes += encoder.encode(String.fromCodePoint(code)).length;
    if (code > 0xffff) i++;
  }
  return line.length;
}
