#!/usr/bin/env node
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// An MCP server for developing on a ROME VI server: an AI agent (any MCP client) starts and
// stops the server, types console commands and reads what they printed, lists players and
// resources, starts, stops and restarts resources and reads the log.
//
// It runs the server as its own child and drives the server's console on standard input:
// nothing is opened on the network, and it reads none of the server's files. Plain Node, no
// dependencies. For a development server on your own PC (`development = true` under `[server]`): whoever
// uses the MCP client has the server's console.
//
//   node tools/server-mcp/romevi-server-mcp.mjs --server <romevi-server program> [--dir <folder>]
//        [--config <file.toml>] [--start]
//
// Standard output carries only the protocol; the tool's own messages go to standard error.

import { resolve, dirname } from "node:path";
import { createInterface } from "node:readline";
import { parseArgs } from "node:util";
import { ServerProcess } from "./lib/child.mjs";
import { Lines } from "./lib/lines.mjs";
import { answerLine } from "./lib/rpc.mjs";

/** How long the server gets to close when the MCP client goes away, in milliseconds. */
const CLOSE_ON_EXIT_MS = 5000;

const USAGE =
  "usage: romevi-server-mcp.mjs --server <romevi-server program> [--dir <folder>] [--config <file.toml>] [--start]";

function options() {
  const { values } = parseArgs({
    options: {
      server: { type: "string" },
      dir: { type: "string" },
      config: { type: "string" },
      start: { type: "boolean", default: false },
    },
  });
  if (!values.server) {
    process.stderr.write(`${USAGE}\n`);
    process.exit(2);
  }
  return values;
}

function main() {
  const chosen = options();
  const program = resolve(chosen.server);
  const lines = new Lines();
  const server = new ServerProcess({
    program,
    directory: chosen.dir ? resolve(chosen.dir) : dirname(program),
    config: chosen.config,
    lines,
  });
  const context = { server, lines };
  if (chosen.start) {
    process.stderr.write(`${server.start()}\n`);
  }
  // One message at a time, so two console lines' output never mixes.
  let queue = Promise.resolve();
  const input = createInterface({ input: process.stdin });
  input.on("line", (line) => {
    queue = queue.then(async () => {
      const message = await answerLine(context, line);
      if (message !== null) {
        process.stdout.write(`${JSON.stringify(message)}\n`);
      }
    });
  });
  input.on("close", () => {
    queue.then(() => server.stop(CLOSE_ON_EXIT_MS)).then(() => process.exit(0));
  });
}

main();
