// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { cleanLine, MOST_LINE_BYTES, ServerProcess, STOP_WAIT_MS } from "../lib/child.mjs";
import { QUIET_MS } from "../lib/collect.mjs";
import { Lines } from "../lib/lines.mjs";
import { answerLine } from "../lib/rpc.mjs";
import { callTool } from "../lib/tools.mjs";
import { FakeChild, fakeSpawn, flush, ManualTimers } from "./fakes.mjs";

function setUp({ config } = {}) {
  const child = new FakeChild();
  const { spawn, calls } = fakeSpawn(child);
  const lines = new Lines();
  const timers = new ManualTimers();
  const server = new ServerProcess({ program: "/srv/romevi-server", directory: "/srv", config, lines, spawn, timers });
  return { child, calls, lines, timers, server, context: { server, lines, timers } };
}

test("a console line is one line, not empty and not too long", () => {
  assert.equal(cleanLine("  restart\r\nshops "), "restart shops");
  assert.throws(() => cleanLine(" \n "), /empty/);
  assert.throws(() => cleanLine("x".repeat(MOST_LINE_BYTES + 1)), /at most/);
});

test("the server runs serve in its folder, without colours, with the chosen .toml", () => {
  const { calls, server } = setUp({ config: "dev.toml" });
  assert.match(server.start(), /started \(process 4242\)/);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].program, "/srv/romevi-server");
  assert.deepEqual(calls[0].args, ["serve", "--config", "dev.toml"]);
  assert.equal(calls[0].options.cwd, "/srv");
  assert.equal(calls[0].options.env.NO_COLOR, "1");
  assert.match(server.start(), /already runs/);
  assert.equal(calls.length, 1);
});

test("typing before the server runs is refused", () => {
  const { server } = setUp();
  assert.throws(() => server.send("players"), /not running/);
});

test("the status says when the log announced development mode", async () => {
  const { child, server } = setUp();
  server.start();
  assert.equal(server.status().development_mode, false);
  child.stderr.write("12:00:00  server  development mode: no license, not listed\n");
  await flush();
  assert.deepEqual(server.status(), { running: true, process: 4242, development_mode: true, last_line: 2 });
});

test("stop types quit and waits for the server to close", async () => {
  const { child, server } = setUp();
  server.start();
  const stopped = server.stop();
  assert.deepEqual(child.typed, ["quit\n"]);
  child.exit(0);
  assert.equal(await stopped, "the server closed");
  assert.equal(child.killed, false);
});

test("stop kills a server that does not close in time", async () => {
  const { child, server, timers } = setUp();
  server.start();
  const stopped = server.stop();
  timers.advance(STOP_WAIT_MS);
  assert.match(await stopped, /killed/);
  assert.equal(child.killed, true);
});

test("a console command gives back what the server printed after it", async () => {
  const { child, context, timers } = setUp();
  context.server.start();
  const call = callTool(context, "server_command", { line: "players" });
  assert.deepEqual(child.typed, ["players\n"]);
  child.stdout.write("1 of 8 slots\n    1  ana\n");
  await flush();
  timers.advance(QUIET_MS);
  const { text, isError } = await call;
  assert.equal(isError, false);
  assert.equal(text, "1 of 8 slots\n    1  ana");
});

test("a resource change types the console's command; a bad name types nothing", async () => {
  const { child, context, timers } = setUp();
  context.server.start();
  const call = callTool(context, "resource", { action: "restart", name: "shops" });
  timers.advance(5000);
  assert.equal((await call).text, "(no output)");
  assert.deepEqual(child.typed, ["restart shops\n"]);
  for (const name of ["shops; quit", "two words", ""]) {
    await assert.rejects(callTool(context, "resource", { action: "stop", name }), /folder/);
  }
  await assert.rejects(callTool(context, "resource", { action: "quit", name: "shops" }), /action/);
  assert.deepEqual(child.typed, ["restart shops\n"]);
});

test("the log query gives the lines after a number and the last number", async () => {
  const { context, lines } = setUp();
  lines.add("log", "one");
  lines.add("log", "error: two");
  lines.add("mcp", "three");
  const all = JSON.parse((await callTool(context, "server_log", { since: 1 })).text);
  assert.deepEqual(all, { last: 3, lines: ["error: two", "[server-mcp] three"] });
  const problems = JSON.parse((await callTool(context, "server_log", { problems: true })).text);
  assert.deepEqual(problems.lines, ["error: two"]);
});

test("the protocol answers initialize, lists the tools and skips notifications", async () => {
  const { context } = setUp();
  const init = await answerLine(context, JSON.stringify({ jsonrpc: "2.0", id: 1, method: "initialize", params: {} }));
  assert.equal(init.result.serverInfo.name, "romevi-server");
  assert.deepEqual(init.result.capabilities, { tools: {} });
  const list = await answerLine(context, JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list" }));
  const names = list.result.tools.map((tool) => tool.name);
  assert.deepEqual(names, ["server_start", "server_stop", "server_status", "server_command", "server_log", "players", "resources", "resource"]);
  assert.equal(await answerLine(context, JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" })), null);
  assert.equal((await answerLine(context, "{not json")).error.code, -32700);
  assert.equal((await answerLine(context, JSON.stringify({ jsonrpc: "2.0", id: 3, method: "nope" }))).error.code, -32601);
});

test("a failing tool call is a tool error, not a protocol error", async () => {
  const { context } = setUp();
  const call = { jsonrpc: "2.0", id: 4, method: "tools/call", params: { name: "players", arguments: {} } };
  const reply = await answerLine(context, JSON.stringify(call));
  assert.equal(reply.result.isError, true);
  assert.match(reply.result.content[0].text, /not running/);
  const unknown = await answerLine(context, JSON.stringify({ ...call, params: { name: "rm" } }));
  assert.equal(unknown.result.isError, true);
});
