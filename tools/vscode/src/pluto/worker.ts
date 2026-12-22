// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The Pluto check's worker thread (dist/pluto-worker.js): compiles each text it is sent and
// answers with what Pluto said. The extension terminates it when a text takes too long.
import { parentPort } from 'worker_threads';
import { Compiler, loadCompiler } from './compile';

export interface CompileRequest {
  id: number;
  text: string;
}

export interface CompileAnswer {
  id: number;
  error?: string;
  warnings: string[];
  /** The compiler itself failed (it could not load, or it stopped). */
  failed?: string;
}

const compiler: Promise<Compiler> = loadCompiler(__dirname);

parentPort?.on('message', (request: CompileRequest) => {
  compiler.then(
    (pluto) => {
      let answer: CompileAnswer;
      try {
        answer = { id: request.id, ...pluto.compile(request.text) };
      } catch (error) {
        answer = { id: request.id, warnings: [], failed: (error as Error).message };
      }
      parentPort?.postMessage(answer);
    },
    (error: Error) => parentPort?.postMessage({ id: request.id, warnings: [], failed: error.message }),
  );
});
