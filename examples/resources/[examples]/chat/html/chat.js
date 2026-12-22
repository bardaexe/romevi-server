// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The page side: it shows the lines the server sends, and while the line is open sends what the
// player typed (Enter) or closes it (Escape). Every text is put in with textContent, never as
// HTML, so what a player writes is shown as text and cannot become part of the page.

// How many lines the page keeps.
const KEPT_LINES = 50;
// How long after the last line the lines fade while nobody types, in milliseconds.
const FADE_AFTER_MS = 10000;

const chat = document.getElementById('chat');
const lines = document.getElementById('lines');
const input = document.getElementById('input');
let fadeTimer = null;

// Show the lines now, and fade them later unless the line is open.
function wake() {
  chat.classList.remove('faded');
  clearTimeout(fadeTimer);
  fadeTimer = setTimeout(() => {
    if (input.hidden) chat.classList.add('faded');
  }, FADE_AFTER_MS);
}

// A line: `author` in front of it, or none for the server's own (`kind` is its style).
function addLine(author, text, kind) {
  const item = document.createElement('li');
  if (author) {
    const name = document.createElement('span');
    name.className = 'author';
    name.textContent = author;
    item.appendChild(name);
  } else {
    item.className = kind;
  }
  item.appendChild(document.createTextNode(text));
  lines.appendChild(item);
  while (lines.children.length > KEPT_LINES) lines.removeChild(lines.firstChild);
  wake();
}

Nui.onMessage((data) => {
  if (data.action === 'line') {
    addLine(data.author, String(data.text), 'server');
  } else if (data.action === 'notice') {
    addLine(null, String(data.text), 'notice');
  } else if (data.action === 'open') {
    input.hidden = false;
    input.value = '';
    input.focus();
    wake();
  } else if (data.action === 'close') {
    input.hidden = true;
    input.blur();
    wake();
  } else if (data.action === 'clear') {
    lines.replaceChildren();
  }
});

input.addEventListener('keydown', (event) => {
  if (event.key === 'Enter') {
    event.preventDefault();
    Nui.call('send', { text: input.value });
    input.value = '';
  } else if (event.key === 'Escape') {
    event.preventDefault();
    Nui.call('close');
  }
});

chat.classList.add('faded');
