// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The page's `Nui` object (the bridge every page is given), run in Node with a stand-in for the
//! browser: `Nui.resource`, `Nui.dui`, `Nui.call` to the page's own address with its secret,
//! `Nui.onMessage`, and the word to the frame holder that the page is ready for its messages.
//! Skipped, with a note, where `node` is not installed.
use std::{path::PathBuf, process::Command};

const BRIDGE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/bridge.js"));

/// A browser's window, as far as the bridge and the page need one.
const BEFORE: &str = r#"
const assert = require('node:assert');
globalThis.window = globalThis;
const parent = { posted: [], postMessage(data) { this.posted.push(data); } };
window.parent = parent;
window.location = { href: 'https://hud.server.romevi/ui/index.html' };
const heard = [], loads = [];
window.addEventListener = (type, fn) => {
  if (type === 'message') heard.push(fn);
  if (type === 'load') loads.push(fn);
};
globalThis.document = { readyState: 'loading' };
globalThis.requestAnimationFrame = (fn) => setTimeout(fn, 16);
function deliver(data, source = parent) {
  const event = { source, data, stopImmediatePropagation() {} };
  heard.forEach((fn) => fn(event));
}
globalThis.XMLHttpRequest = function () {};
XMLHttpRequest.prototype.open = function () {};
XMLHttpRequest.prototype.send = function () {};
// The page's host: what the bridge sends to its own address, answered as the server would.
const sent = [];
window.fetch = async (url, init) => {
  const body = decodeURIComponent(init.headers.get('X-Nui-Body') || '');
  sent.push({ url, method: init.method, token: init.headers.get('X-Nui-Token'), body });
  if (url === '/__nui/callback/buy') {
    return new Response(JSON.stringify({ paid: true, item: JSON.parse(body).item }), { status: 200 });
  }
  if (url === '/__nui/callback/nothing') return new Response('null', { status: 200 });
  if (url === '/__nui/callback/broken') {
    return new Response(JSON.stringify({ error: 'the callback failed' }), { status: 500 });
  }
  return new Response(JSON.stringify({ error: 'no such callback' }), { status: 404 });
};
"#;

const AFTER: &str = r#"
(async () => {
  assert.strictEqual(Nui.resource, 'hud');
  // A page drawn into the world knows its DUI's number.
  assert.strictEqual(Nui.dui, 4);
  assert.ok(Object.isFrozen(Nui));
  // Not ready for messages: the page's code does not listen yet.
  assert.deepStrictEqual(parent.posted, []);

  // A call goes to the page's own address with its secret, its data as JSON.
  assert.deepStrictEqual(await Nui.call('buy', { item: 'water' }), { paid: true, item: 'water' });
  assert.deepStrictEqual(sent[0], {
    url: '/__nui/callback/buy', method: 'POST', token: 'secret', body: '{"item":"water"}',
  });
  assert.strictEqual(await Nui.call('nothing'), null);
  assert.strictEqual(sent[1].body, 'null');
  await assert.rejects(Nui.call('missing', {}), /Nui\.call\('missing'\): no such callback/);
  await assert.rejects(Nui.call('broken'), (error) => error.status === 500);
  await assert.rejects(Nui.call('bad name'), TypeError);

  // Messages from the resource reach every handler; the holder's own do not, nor other windows'.
  const got = [], again = [];
  Nui.onMessage((data) => got.push(data));
  Nui.onMessage((data) => again.push(data));
  deliver({ action: 'open', items: [1, 2] });
  deliver('hello');
  deliver({ __nui: 'ping' });
  deliver({ text: 'elsewhere' }, {});
  assert.deepStrictEqual(got, [{ action: 'open', items: [1, 2] }, 'hello']);
  assert.deepStrictEqual(again, got);
  assert.deepStrictEqual(parent.posted, [{ __nui: 'pong' }]);
  assert.throws(() => Nui.onMessage('not a function'), TypeError);

  // Ready once the page listens and has loaded and drawn itself, and said once.
  await new Promise((resolve) => setTimeout(resolve, 150));
  assert.deepStrictEqual(parent.posted, [{ __nui: 'pong' }]);
  loads.forEach((fn) => fn());
  window.addEventListener('message', () => {});
  // However busy the machine: wait for the word (up to 10 s), then a little longer for a
  // second one that must not come.
  for (let waited = 0; parent.posted.length < 2 && waited < 10000; waited += 20) {
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  await new Promise((resolve) => setTimeout(resolve, 150));
  assert.deepStrictEqual(parent.posted, [{ __nui: 'pong' }, { __nui: 'ready' }]);
  console.log('page ok');
})().catch((error) => { console.error(error); process.exit(1); });
"#;

/// An engine that, as the one we ship, may empty what a page has focused when its window is
/// focused, and tells the page of keys and of focus lost.
const FOCUS_BEFORE: &str = r#"
const assert = require('node:assert');
globalThis.window = globalThis;
const parent = { posted: [], postMessage(data) { this.posted.push(data); } };
window.parent = parent;
const fns = { message: [], keydown: [], blur: [], load: [] };
window.addEventListener = (type, fn) => (fns[type] || (fns[type] = [])).push(fn);
const fire = (type, event) => fns[type].forEach((fn) => fn(event));
const body = { nodeName: 'BODY' };
let has = false;
globalThis.document = { readyState: 'complete', body, activeElement: body, hasFocus: () => has };
window.focus = () => { has = true; document.activeElement = body; };
const line = { nodeName: 'INPUT', focus() { has = true; document.activeElement = line; } };
const holder = (data) => fire('message', { source: parent, data, stopImmediatePropagation() {} });
const lose = () => {
  const at = document.activeElement;
  document.activeElement = body;
  if (at !== body) fire('blur', { target: at });
  has = false;
  fire('blur', { target: window });
};
const key = () => fire('keydown', { isTrusted: true, target: document.activeElement });
const turn = () => new Promise((resolve) => setTimeout(resolve, 5));
"#;

const FOCUS_AFTER: &str = r#"
(async () => {
  // Told to open its line, then given the keys: the line keeps them.
  line.focus();
  holder({ __nui: 'focus' });
  assert.strictEqual(document.activeElement, line);
  key();
  // What was given back a moment ago arrives only now: the page takes the keys again.
  lose();
  await turn();
  assert.ok(has);
  assert.strictEqual(document.activeElement, line);
  key();
  document.activeElement = body;
  key();
  // Given back: how many came is told, and the page does not take them again.
  holder({ __nui: 'unfocus' });
  assert.deepStrictEqual(parent.posted, [{ __nui: 'keys', keys: 3, field: 2 }]);
  lose();
  await turn();
  assert.ok(!has);
  // Given with a field still the page's own: its window has the keys, and that field.
  document.activeElement = line;
  holder({ __nui: 'focus' });
  assert.ok(has);
  assert.strictEqual(document.activeElement, line);
  console.log('page ok');
})().catch((error) => { console.error(error); process.exit(1); });
"#;

#[test]
fn the_page_object_calls_the_server_and_hears_its_messages() {
    run("nui-bridge-page.js", BEFORE, AFTER);
}

#[test]
fn a_page_given_the_keyboard_keeps_the_field_it_opened() {
    run("nui-bridge-focus.js", FOCUS_BEFORE, FOCUS_AFTER);
}

/// The bridge between `before` and `after`, in Node.
fn run(name: &str, before: &str, after: &str) {
    let quote = |text: &str| serde_json::to_string(text).unwrap();
    let bridge = BRIDGE
        .replace("__RESOURCE__", &quote("hud"))
        .replace("__TOKEN__", &quote("secret"))
        .replace("__DUI__", "4");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let script = dir.join(name);
    std::fs::write(&script, format!("{before}\n{bridge}\n{after}")).unwrap();
    let output = match Command::new("node").arg(&script).output() {
        Ok(output) => output,
        Err(error) => {
            eprintln!("skipped: node is not installed ({error})");
            return;
        }
    };
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "page ok");
}
