// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// The page side. The in-game function sends it messages, heard by Nui.onMessage; its buttons
// call the game with Nui.call, which the in-game function answers itself (Nui.OnCallback).

const $ = (id) => document.getElementById(id);
document.title = Nui.resource;

Nui.onMessage((data) => {
  if (data.action === 'title') {
    $('title').textContent = data.text;
  } else if (data.action === 'health') {
    $('health').textContent = data.value;
  } else if (data.action === 'where') {
    $('where').textContent = `${data.x.toFixed(0)}, ${data.y.toFixed(0)}, ${data.z.toFixed(0)}`;
  } else if (data.action === 'note') {
    $('note').textContent = data.text;
    $('note').hidden = !data.text;
  } else if (data.action === 'panel') {
    $('panel').hidden = !data.open;
    if (data.open) $('text').focus();
  }
});

$('ping').addEventListener('click', () => Nui.call('ping', { text: $('text').value }));
$('close').addEventListener('click', () => Nui.call('close'));
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') Nui.call('close');
});
