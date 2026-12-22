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
  const load = mod.cwrap('luaL_loadbufferx', 'number', ['number', 'array', 'number', 'string', 'string']) as (
    state: number,
    bytes: Uint8Array,
    size: number,
    name: string,
    mode: string,
  ) => number;
  const toString = mod.cwrap('lua_tolstring', 'string', ['number', 'number', 'number']) as (state: number, index: number, size: number) => string;
  const setTop = mod.cwrap('lua_settop', null, ['number', 'number']) as (state: number, top: number) => void;
  const state = newState();
  const encoder = new TextEncoder();
  return {
    compile(text: string): CompileResult {
      stderr = [];
      const bytes = encoder.encode(text);
      const status = load(state, bytes, bytes.length, `=${CHUNK}`, 't');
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
