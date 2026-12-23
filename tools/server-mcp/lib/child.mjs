// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The ROME VI server as this tool's child process: its console on standard input (one command
// per line, as when the server runs as a service), its log and the console's answers kept in
// `Lines`. Nothing is opened on the network and no file of the server's is read.

import { spawn as spawnProcess } from "node:child_process";
import { DEVELOPMENT_MARK, lineSplitter } from "./lines.mjs";
import { REAL_TIMERS } from "./collect.mjs";

/** How long `stop` waits for the server to close after `quit` before killing it, in ms. */
export const STOP_WAIT_MS = 15000;

/** The longest console line this tool sends, in bytes. */
export const MOST_LINE_BYTES = 1024;

/** A console line made safe to send: one line, not empty, not too long. */
export function cleanLine(line) {
  const one = String(line ?? "")
    .replace(/[\r\n]+/g, " ")
    .trim();
  if (one === "") {
    throw new Error("the console line is empty");
  }
  if (Buffer.byteLength(one, "utf8") > MOST_LINE_BYTES) {
    throw new Error(`a console line is at most ${MOST_LINE_BYTES} bytes`);
  }
  return one;
}

export class ServerProcess {
  /**
   * `program`: the romevi-server program. `directory`: the folder it runs in. `config`: a .toml
   * to read instead of server.toml. `spawn` and `timers` are replaced in tests.
   */
  constructor({ program, directory, config, lines, spawn = spawnProcess, timers = REAL_TIMERS }) {
    Object.assign(this, { program, directory, config, lines, spawn, timers });
    this.child = null;
    this.development = false;
  }

  running() {
    return this.child !== null && this.child.exitCode === null && this.child.signalCode === null;
  }

  /** Starts the server; a running one is left alone. */
  start() {
    if (this.running()) {
      return `the server already runs (process ${this.child.pid})`;
    }
    const args = ["serve", ...(this.config ? ["--config", this.config] : [])];
    const child = this.spawn(this.program, args, {
      cwd: this.directory,
      env: { ...process.env, NO_COLOR: "1" },
      stdio: ["pipe", "pipe", "pipe"],
      windowsHide: true,
    });
    this.child = child;
    this.development = false;
    this.follow(child.stdout, "console");
    this.follow(child.stderr, "log");
    child.stdin.on("error", (error) => this.lines.add("mcp", `the console input closed: ${error.message}`));
    child.on("error", (error) => {
      this.lines.add("mcp", `the server program failed: ${error.message}`);
      if (child.pid === undefined && this.child === child) {
        this.child = null;
      }
    });
    child.on("exit", (code, signal) =>
      this.lines.add("mcp", `the server stopped (${signal ? `signal ${signal}` : `exit code ${code}`})`),
    );
    if (child.pid === undefined) {
      this.child = null;
      return `the server could not start: is ${this.program} the romevi-server program?`;
    }
    this.lines.add("mcp", `the server started (process ${child.pid})`);
    return `the server started (process ${child.pid}); server_log shows its output`;
  }

  follow(stream, name) {
    const splitter = lineSplitter((text) => {
      if (name === "log" && text.includes(DEVELOPMENT_MARK)) {
        this.development = true;
      }
      this.lines.add(name, text);
    });
    stream.setEncoding("utf8");
    stream.on("data", (chunk) => splitter.push(chunk));
    stream.on("end", () => splitter.end());
  }

  /** Types one line into the console. */
  send(line) {
    if (!this.running()) {
      throw new Error("the server is not running: call server_start first");
    }
    this.child.stdin.write(`${cleanLine(line)}\n`);
  }

  /** Closes the server with `quit`; kills it when it has not closed after `waitMs`. */
  stop(waitMs = STOP_WAIT_MS) {
    if (!this.running()) {
      return Promise.resolve("the server is not running");
    }
    const child = this.child;
    return new Promise((resolve) => {
      const killer = this.timers.setTimeout(() => {
        resolve(`the server did not close within ${waitMs} ms after quit: it was killed`);
        child.kill();
      }, waitMs);
      child.once("exit", () => {
        this.timers.clearTimeout(killer);
        resolve("the server closed");
      });
      this.send("quit");
    });
  }

  /** What `server_status` reports. */
  status() {
    return {
      running: this.running(),
      process: this.running() ? this.child.pid : null,
      development_mode: this.running() && this.development,
      last_line: this.lines.count,
    };
  }
}
