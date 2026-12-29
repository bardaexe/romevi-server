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

/// An app's page in the phone: two buttons over a text field, and what the bridge asks for.
const PHONE_BEFORE: &str = r#"
const assert = require('node:assert');
globalThis.window = globalThis;
const parent = { postMessage() {} };
window.parent = parent;
const heard = [], caught = {};
window.addEventListener = (type, fn) => { if (type === 'message') heard.push(fn); };
const turn = () => new Promise((resolve) => setTimeout(resolve, 80));
let prevent = null;
const element = (nodeName, top) => ({
  nodeName, type: nodeName === 'INPUT' ? 'text' : '', tabIndex: 0, clicks: 0, keys: [],
  getBoundingClientRect: () => ({ left: 0, top, width: 100, height: 40 }),
  focus() { document.activeElement = this; caught.focusin(); },
  blur() { document.activeElement = body; caught.focusout(); },
  click() { this.clicks += 1; },
  dispatchEvent(event) {
    this.keys.push(event.type + ' ' + event.key);
    return !(event.type === 'keydown' && event.key === prevent);
  },
});
const body = element('BODY', 0);
const list = [element('BUTTON', 0), element('BUTTON', 50), element('INPUT', 100)];
globalThis.document = {
  readyState: 'complete', body, activeElement: body, hasFocus: () => true,
  querySelectorAll: () => list,
  addEventListener: (type, fn) => { caught[type] = fn; },
};
globalThis.KeyboardEvent = function (type, init) { return { type, ...init }; };
window.scrollBy = () => {};
const asked = [];
window.fetch = async (url, init) => {
  asked.push([url.split('/').pop(), JSON.parse(decodeURIComponent(init.headers.get('X-Nui-Body')))]);
  return new Response('null', { status: 200 });
};
const press = (key) => {
  let going = true;
  const event = { source: parent, data: { __nui: 'press', key }, stopImmediatePropagation() { going = false; } };
  for (const fn of heard) if (going) fn(event);
};
"#;

const PHONE_AFTER: &str = r#"
(async () => {
  assert.strictEqual(Nui.dui, null);
  assert.ok(Nui.phone);
  // The arrows move the focus, accept clicks.
  press('down');
  assert.strictEqual(document.activeElement, list[0]);
  press('down');
  press('accept');
  assert.strictEqual(list[1].clicks, 1);
  assert.deepStrictEqual(list[1].keys, ['keydown Enter', 'keyup Enter']);
  // A text field gets the keyboard; back leaves the field first, then the app.
  press('down');
  await turn();
  press('back');
  await turn();
  press('back');
  // What the page takes for itself stays the page's.
  prevent = 'Escape';
  press('back');
  prevent = 'ArrowDown';
  press('down');
  assert.strictEqual(document.activeElement, body);
  Nui.phone.setFocus(true, true);
  assert.deepStrictEqual(asked, [
    ['phone:typing', { on: true }], ['phone:stay', null], ['phone:typing', { on: false }],
    ['phone:home', null], ['phone:stay', null], ['phone:focus', { focus: true, cursor: true }],
  ]);
  console.log('page ok');
})().catch((error) => { console.error(error); process.exit(1); });
"#;

#[test]
fn an_apps_page_in_the_phone_is_worked_with_the_phones_buttons() {
    let view = romevi_nui::ipc::PHONE_VIEW.to_string();
    run_as("nui-bridge-phone.js", &view, PHONE_BEFORE, PHONE_AFTER);
}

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
    run_as(name, "4", before, after);
}

/// [`run`], as the page of view `dui`.
fn run_as(name: &str, dui: &str, before: &str, after: &str) {
    let quote = |text: &str| serde_json::to_string(text).unwrap();
    let bridge = BRIDGE
        .replace("__RESOURCE__", &quote("hud"))
        .replace("__TOKEN__", &quote("secret"))
        .replace("__DUI__", dui);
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
    // The page's line, marked with its resource and the place of the call for the log.
    let said = String::from_utf8_lossy(&output.stdout);
    let marked: Vec<&str> = said.trim().split('\u{1}').collect();
    assert_eq!(marked.len(), 4, "{said:?}");
    assert_eq!((marked[1], marked[3]), ("hud", "page ok"));
    assert!(marked[2].contains(name), "{said:?}");
}

const SMOOTH: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/smooth.js"));

/// A page 100 pixels high with a list in it, its frames 8 ms apart, and what the wheel does to it.
const SCROLLED: &str = r#"
const assert = require('assert');
let clock = 0;
let asked = [];
const heard = { early: {}, late: {} };
globalThis.requestAnimationFrame = (fn) => { asked.push(fn); };
Object.defineProperty(globalThis, 'performance', { value: { now: () => clock } });
globalThis.EventTarget = function () {};
EventTarget.prototype.addEventListener = (type, fn, how) => {
  const when = how.capture ? heard.early : heard.late;
  (when[type] ||= []).push(fn);
};
globalThis.window = globalThis;
const element = (style, height, inside, parentNode) => {
  let top = 0;
  return {
    nodeType: 1, style: {}, overflowY: style, clientHeight: height, scrollHeight: inside,
    parentNode, isConnected: true,
    get scrollTop() { return top; },
    set scrollTop(value) { top = Math.min(Math.max(value, 0), inside - height); },
  };
};
const root = element('visible', 100, 100, null);
const list = element('auto', 50, 1000, root);
const row = element('visible', 20, 20, list);
let over = 0;
let shown = 0;
root.appendChild = (pixel) => { over += 1; shown += 1; pixel.isConnected = true; };
const pixel = () => ({ style: {}, isConnected: false, remove() { over -= 1; this.isConnected = false; } });
globalThis.document = { documentElement: root, scrollingElement: root, createElement: pixel };
globalThis.getComputedStyle = (of) => ({ overflowY: of.overflowY });
const wheel = (deltaY, taken = false, target = row) => {
  const event = {
    deltaY, deltaMode: 0, ctrlKey: false, defaultPrevented: taken, target,
    preventDefault() { this.defaultPrevented = true; },
  };
  for (const fn of heard.late.wheel) fn(event);
  return event.defaultPrevented;
};
const frame = () => {
  clock += 8;
  const now = asked;
  asked = [];
  now.forEach((fn) => fn(clock));
};
const settle = () => { let frames = 0; while (asked.length) { frame(); frames += 1; assert(frames < 200); } };
"#;
const THEN: &str = r#"
// One notch: its whole way, in many steps that only get smaller, and nothing asked for after.
assert(wheel(100), 'the engine does not jump there itself');
let steps = [], last = 0;
while (asked.length) { frame(); steps.push(list.scrollTop - last); last = list.scrollTop; }
steps = steps.filter((step) => step > 0);
assert(Math.abs(list.scrollTop - 100) < 0.01, String(list.scrollTop));
assert(steps.length > 8 && steps[0] < 20, String(steps));
assert(steps.slice(0, -1).every((step, at) => at === 0 || step < steps[at - 1]), String(steps));
assert.strictEqual(shown, 0, 'scrolling has nothing drawn anew');
// Three at once go three times as far; the other way ends the way before.
wheel(100); wheel(100); wheel(100);
settle();
assert(Math.abs(list.scrollTop - 400) < 0.01, String(list.scrollTop));
wheel(100); frame(); wheel(-100);
settle();
assert(list.scrollTop < 330, String(list.scrollTop));
// At its end nothing scrolls, and the engine may do what it does.
list.scrollTop = 5000;
assert(!wheel(100));
settle();
// A page that takes the wheel itself, and one that moves its list meanwhile, have their way.
list.scrollTop = 0;
assert(wheel(100, true));
settle();
assert.strictEqual(list.scrollTop, 0);
wheel(100); frame(); list.scrollTop = 700;
settle();
assert.strictEqual(list.scrollTop, 700);
// A move of the pointer is drawn with the next frames for a moment, but not while the wheel scrolls.
heard.early.mousemove.forEach((fn) => fn({}));
frame();
assert.strictEqual(over, 1);
settle();
assert.deepStrictEqual([over, shown], [0, 1], 'nothing is left over the page');
wheel(-100);
heard.early.mousemove.forEach((fn) => fn({}));
settle();
assert.strictEqual(shown, 1);
console.log('page ok');
"#;

#[test]
fn a_notch_of_the_wheel_scrolls_over_several_frames_and_the_page_may_take_it() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let script = dir.join("nui-smooth-page.js");
    std::fs::write(&script, format!("{SCROLLED}\n{SMOOTH}\n{THEN}")).unwrap();
    let output = match Command::new("node").arg(&script).output() {
        Ok(output) => output,
        Err(error) => {
            eprintln!("skipped: node is not installed ({error})");
            return;
        }
    };
    let words = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    assert!(output.status.success(), "{}", words(&output.stderr));
    assert_eq!(words(&output.stdout), "page ok");
}
