// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// The page side. It hears the server through Nui.onMessage and calls it with Nui.call; the
// other end is server.lua.

const $ = (id) => document.getElementById(id);
document.title = Nui.resource;

Nui.onMessage((data) => {
  if (data.action === 'hud') {
    $('hud-text').textContent = data.text;
    $('hud').hidden = false;
  } else if (data.action === 'uptime') {
    $('uptime').textContent = `${data.seconds}s`;
  } else if (data.action === 'panel') {
    $('panel').hidden = !data.open;
    if (data.open) {
      $('clicks').textContent = data.clicks;
      $('note').focus();
    }
  }
});

$('click').addEventListener('click', async () => {
  const answer = await Nui.call('click', { note: $('note').value });
  $('clicks').textContent = answer.clicks;
});

$('close').addEventListener('click', () => Nui.call('close'));

document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !$('panel').hidden) Nui.call('close');
});

// Tell the server the page has loaded; messages sent before this are not heard.
Nui.call('ready').then((answer) => {
  $('name').textContent = answer.name;
  $('clicks').textContent = answer.clicks;
});
