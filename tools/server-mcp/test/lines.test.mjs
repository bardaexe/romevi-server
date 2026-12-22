// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { clampWait, collectAfter, LEAST_WAIT_MS, MOST_WAIT_MS, QUIET_MS } from "../lib/collect.mjs";
import { Lines, lineSplitter, selectLines } from "../lib/lines.mjs";
import { ManualTimers } from "./fakes.mjs";

test("lines are numbered, keep only the newest and lose their colour codes", () => {
  const lines = new Lines(2);
  lines.add("log", "\x1b[38;5;75mone\x1b[0m");
  lines.add("log", "two");
  lines.add("console", "three");
  assert.equal(lines.count, 3);
  assert.deepEqual(
    lines.after(0).map((entry) => [entry.number, entry.text]),
    [
      [2, "two"],
      [3, "three"],
    ],
  );
  assert.deepEqual(lines.after(2).map((entry) => entry.text), ["three"]);
});

test("the splitter hands over whole lines only, and the last part at the end", () => {
  const seen = [];
  const splitter = lineSplitter((text) => seen.push(text));
  splitter.push("first\r\nsec");
  assert.deepEqual(seen, ["first"]);
  splitter.push("ond\nthi");
  splitter.end();
  assert.deepEqual(seen, ["first", "second", "thi"]);
});

test("a log query filters by text and by problems, newest last", () => {
  const lines = new Lines();
  for (const text of ["resource shops started", "script error: shops/x", "warning: slow", "Shops stopped"]) {
    lines.add("log", text);
  }
  const texts = (query) => selectLines(lines.after(0), query).map((entry) => entry.text);
  assert.deepEqual(texts({ filter: "shops", most: 10 }), ["resource shops started", "script error: shops/x", "Shops stopped"]);
  assert.deepEqual(texts({ problems: true, most: 10 }), ["script error: shops/x", "warning: slow"]);
  assert.deepEqual(texts({ most: 1 }), ["Shops stopped"]);
});

test("an answer ends once the server has been quiet after its last line", async () => {
  const lines = new Lines();
  const timers = new ManualTimers();
  lines.add("log", "before");
  const answer = collectAfter(lines, lines.count, { waitMs: 5000, timers });
  lines.add("console", "a");
  timers.advance(QUIET_MS - 1);
  lines.add("console", "b");
  timers.advance(QUIET_MS);
  const entries = await answer;
  assert.deepEqual(entries.map((entry) => entry.text), ["a", "b"]);
  assert.equal(timers.pending.size, 0);
});

test("an answer with no output ends at the longest wait", async () => {
  const lines = new Lines();
  const timers = new ManualTimers();
  const answer = collectAfter(lines, 0, { waitMs: 1000, timers });
  timers.advance(999);
  assert.equal(lines.listeners.size, 1, "still waiting");
  timers.advance(1);
  assert.deepEqual(await answer, []);
  assert.equal(lines.listeners.size, 0);
});

test("a wait asked for stays between the least and the most", () => {
  assert.equal(clampWait(undefined), 2000);
  assert.equal(clampWait("nonsense", 5000), 5000);
  assert.equal(clampWait(1), LEAST_WAIT_MS);
  assert.equal(clampWait(10 ** 9), MOST_WAIT_MS);
});
