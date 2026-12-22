// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// Pluto's own compiler (npm libpluto 0.14.0, WebAssembly) asked to compile a script, never to
// run it: `luaL_loadbufferx` in text mode, then the function it made is dropped. Runs in the
// check's worker thread (worker.ts). Pluto writes its warnings through its default warning
// function, to stderr: they are caught from there.
import * as path from 'path';
import { CHUNK } from './chunk';

/** What compiling a text gave: the error message if it did not compile, and every warning. */
export interface CompileResult {
  error?: string;
  warnings: string[];
}

export interface Compiler {
  compile(text: string): CompileResult;
}

/**
 * The text goes to Pluto in pieces: each lies on the WebAssembly stack for its call, and that
 * stack is 64 KiB. Pluto's own memory holds the whole text, which grows.
 */
const PIECE_BYTES = 16 * 1024;

/** The pieces joined at once: a Lua state promises room for 20 values. */
const PIECES_AT_ONCE = 16;

/** What Pluto starts each warning with when it writes it to stderr. */
const WARNING_START = 'Pluto warning: ';

interface EmscriptenModule {
  cwrap(name: string, returns: string | null, args: string[]): (...args: unknown[]) => unknown;
}

type ModuleFactory = (options: Record<string, unknown>) => Promise<EmscriptenModule>;

/** Loads the WebAssembly compiler; `wasmDir` holds libpluto.wasm. */
export async function loadCompiler(wasmDir: string): Promise<Compiler> {
  let stderr: string[] = [];
  const factory = require('libpluto/libpluto.js') as ModuleFactory;
  const mod = await factory({
    locateFile: (file: string) => path.join(wasmDir, file),
    print: () => undefined,
    printErr: (line: string) => stderr.push(line),
  });
  const newState = mod.cwrap('luaL_newstate', 'number', []) as () => number;
  const load = mod.cwrap('luaL_loadbufferx', 'number', ['number', 'number', 'number', 'string', 'string']) as (
    state: number,
    bytes: number,
    size: number,
    name: string,
    mode: string,
  ) => number;
  const toString = mod.cwrap('lua_tolstring', 'string', ['number', 'number', 'number']) as (state: number, index: number, size: number) => string;
  const addressOf = mod.cwrap('lua_tolstring', 'number', ['number', 'number', 'number']) as (state: number, index: number, size: number) => number;
  const pushBytes = mod.cwrap('lua_pushlstring', 'number', ['number', 'array', 'number']) as (state: number, bytes: Uint8Array, size: number) => number;
  const concat = mod.cwrap('lua_concat', null, ['number', 'number']) as (state: number, count: number) => void;
  const setTop = mod.cwrap('lua_settop', null, ['number', 'number']) as (state: number, top: number) => void;
  const state = newState();
  const encoder = new TextEncoder();
  /** Leaves `bytes` as one string on the state's stack. */
  const pushText = (bytes: Uint8Array) => {
    concat(state, 0);
    let values = 1;
    for (let at = 0; at < bytes.length; at += PIECE_BYTES) {
      const piece = bytes.subarray(at, at + PIECE_BYTES);
      pushBytes(state, piece, piece.length);
      if (++values === PIECES_AT_ONCE) {
        concat(state, values);
        values = 1;
      }
    }
    concat(state, values);
  };
  return {
    compile(text: string): CompileResult {
      stderr = [];
      const bytes = encoder.encode(text);
      pushText(bytes);
      const status = load(state, addressOf(state, -1, 0), bytes.length, `=${CHUNK}`, 't');
      const error = status === 0 ? undefined : toString(state, -1, 0);
      setTop(state, 0);
      return { error, warnings: splitWarnings(stderr) };
    },
  };
}

/** The warnings in stderr's lines: each starts with "Pluto warning: " and runs to the next. */
export function splitWarnings(lines: string[]): string[] {
  const warnings: string[] = [];
  for (const line of lines) {
    if (line.startsWith(WARNING_START)) warnings.push(line.slice(WARNING_START.length));
    else if (warnings.length) warnings[warnings.length - 1] += `\n${line}`;
  }
  return warnings;
}
