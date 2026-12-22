// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The server's output as numbered lines: its log (standard error) and the console's answers
// (standard output), kept in memory, newest last.

/** How many lines are kept; older ones are dropped. */
export const KEPT_LINES = 5000;

/** Colour and cursor escape codes, which a line never needs here. */
const ESCAPE_CODES = /\x1b\[[0-9;?]*[A-Za-z]/g;

/** A log line that reports a problem (the log writes `error:` and `warning:`). */
const PROBLEM = /\b(error|errors|failed|panic|panicked|warning)\b/i;

/** The words the log writes when the server runs in development mode. */
export const DEVELOPMENT_MARK = "development mode:";

export class Lines {
  constructor(kept = KEPT_LINES) {
    this.kept = kept;
    this.entries = [];
    this.count = 0;
    this.listeners = new Set();
  }

  /** Adds one line from `stream` ("log", "console" or "mcp"). */
  add(stream, text) {
    this.count += 1;
    this.entries.push({ number: this.count, stream, text: text.replace(ESCAPE_CODES, "") });
    if (this.entries.length > this.kept) {
      this.entries.shift();
    }
    for (const listener of this.listeners) {
      listener();
    }
  }

  /** Calls `listener` after every new line until the returned function is called. */
  watch(listener) {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** The lines numbered above `number`. */
  after(number) {
    return this.entries.filter((entry) => entry.number > number);
  }
}

/** Splits a stream's chunks into whole lines and hands each to `add`. */
export function lineSplitter(add) {
  let pending = "";
  return {
    push(chunk) {
      pending += chunk;
      const parts = pending.split(/\r?\n/);
      pending = parts.pop();
      for (const part of parts) {
        add(part);
      }
    },
    end() {
      if (pending !== "") {
        add(pending);
      }
      pending = "";
    },
  };
}

/** The `entries` a log query keeps: containing `filter` (any case), problems only, the last `most`. */
export function selectLines(entries, { filter, problems, most }) {
  let chosen = entries;
  if (filter) {
    const needle = String(filter).toLowerCase();
    chosen = chosen.filter((entry) => entry.text.toLowerCase().includes(needle));
  }
  if (problems) {
    chosen = chosen.filter((entry) => PROBLEM.test(entry.text));
  }
  return chosen.slice(-most);
}
