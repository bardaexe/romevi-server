// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The server keeps the notes: each call is answered with all of them.
const list = document.getElementById('notes');
const field = document.getElementById('text');

function show(notes) {
  // An empty Lua table arrives as an object.
  const texts = Array.isArray(notes) ? notes : [];
  list.replaceChildren(...texts.map((text, at) => {
    const row = document.createElement('li');
    const words = document.createElement('span');
    const remove = document.createElement('button');
    words.textContent = text;
    remove.textContent = 'Delete';
    remove.addEventListener('click', () => call('remove', { place: at + 1 }));
    row.append(words, remove);
    return row;
  }));
}

function call(name, data) {
  return Nui.call(name, data).then(show).catch((error) => console.error(error));
}

document.getElementById('new').addEventListener('submit', (event) => {
  event.preventDefault();
  const text = field.value.trim();
  if (!text) return;
  field.value = '';
  call('add', { text });
});

call('notes');
