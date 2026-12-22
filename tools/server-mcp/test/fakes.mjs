// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// Stand-ins for the tests: timers moved by hand and a server process that prints what a test
// tells it to.

import { EventEmitter } from "node:events";
import { PassThrough } from "node:stream";

/** Timers that fire only when `advance` moves the clock past them. */
export class ManualTimers {
  constructor() {
    this.now = 0;
    this.next = 1;
    this.pending = new Map();
    this.setTimeout = (callback, ms) => {
      const id = this.next++;
      this.pending.set(id, { at: this.now + ms, callback });
      return id;
    };
    this.clearTimeout = (id) => this.pending.delete(id);
  }

  /** Moves the clock by `ms`, firing each timer that falls due, earliest first. */
  advance(ms) {
    const end = this.now + ms;
    for (;;) {
      const due = [...this.pending.entries()]
        .filter(([, timer]) => timer.at <= end)
        .sort(([, a], [, b]) => a.at - b.at)[0];
      if (!due) {
        break;
      }
      const [id, timer] = due;
      this.pending.delete(id);
      this.now = timer.at;
      timer.callback();
    }
    this.now = end;
  }
}

/** A child process: what it was given, what was typed into it, and output on demand. */
export class FakeChild extends EventEmitter {
  constructor(pid = 4242) {
    super();
    this.pid = pid;
    this.exitCode = null;
    this.signalCode = null;
    this.stdout = new PassThrough();
    this.stderr = new PassThrough();
    this.typed = [];
    this.stdin = new EventEmitter();
    this.stdin.write = (text) => this.typed.push(text);
    this.killed = false;
  }

  kill() {
    this.killed = true;
    this.exit(null, "SIGTERM");
  }

  exit(code, signal = null) {
    this.exitCode = code;
    this.signalCode = signal;
    this.emit("exit", code, signal);
  }
}

/** A `spawn` that hands out `child` and keeps what it was called with. */
export function fakeSpawn(child) {
  const calls = [];
  const spawn = (program, args, options) => {
    calls.push({ program, args, options });
    return child;
  };
  return { spawn, calls };
}

/** Lets stream events that are already queued run. */
export function flush() {
  return new Promise((resolve) => setImmediate(resolve));
}
