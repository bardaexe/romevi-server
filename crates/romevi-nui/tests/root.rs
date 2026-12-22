// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The frame holder (`assets/root.html`'s `__nui`), run in Node with a stand-in for the browser:
//! a page given the keys before it has loaded gets them again once it is in, and a page without
//! the keys is not given them by loading. Skipped, with a note, where `node` is not installed.
use std::{path::PathBuf, process::Command};

const ROOT: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/root.html"));

/// A browser's window and document, as far as the frame holder needs them.
const BEFORE: &str = r#"
const assert = require('node:assert');
globalThis.window = globalThis;
window.addEventListener = () => {};
const made = [];
globalThis.document = {
  body: { appendChild() {} },
  createElement() {
    const frame = {
      style: {}, loads: [], focused: 0,
      setAttribute() {},
      addEventListener(type, fn) { if (type === 'load') this.loads.push(fn); },
      blur() {}, remove() {},
      contentWindow: { focus() { frame.focused += 1; }, postMessage() {} },
    };
    made.push(frame);
    return frame;
  },
};
function load(frame) { frame.loads.forEach((fn) => fn()); }
"#;

/// The checks, on the frame holder the root page defines.
const AFTER: &str = r#"
const nui = window.__nui;
nui.add('hud', 'https://hud.server.romevi/');
nui.add('menu', 'https://menu.server.romevi/');
const [hud, menu] = made;
nui.focus('hud', true, true);
assert.strictEqual(hud.focused, 1, 'given the keys at once');
load(hud);
assert.strictEqual(hud.focused, 2, 'the page that came in is given the keys again');
load(menu);
assert.strictEqual(menu.focused, 0, 'a page without the keys is not given them by loading');
nui.focus('hud', false, false);
load(hud);
assert.strictEqual(hud.focused, 2, 'a page that gave the keys back is not given them again');
nui.add('__romevi-sites', 'https://__romevi-sites.romevi/');
const question = made[2];
nui.focus('__romevi-sites', true, true);
nui.focus('menu', true, false);
assert.ok(Number(menu.style.zIndex) > Number(hud.style.zIndex), 'the last given the keys is above');
assert.ok(Number(question.style.zIndex) > Number(menu.style.zIndex),
  'a resource\'s page never lies over a question of the framework');
assert.strictEqual(question.style.pointerEvents, 'auto', 'and the question keeps its clicks');
console.log('root ok');
"#;

/// The script of the root page, between its `<script>` tags.
fn root_script() -> &'static str {
    let start = ROOT.find("<script>").expect("the root page has a script") + "<script>".len();
    let end = ROOT
        .rfind("</script>")
        .expect("the root page's script ends");
    &ROOT[start..end]
}

#[test]
fn a_page_that_loads_after_it_was_given_the_keys_gets_them() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let script = dir.join("nui-root-focus.js");
    std::fs::write(&script, format!("{BEFORE}\n{}\n{AFTER}", root_script())).unwrap();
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
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "root ok");
}
