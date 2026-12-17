// SPDX-License-Identifier: LGPL-3.0-or-later
// From XEL's xel_character, ui/demo.js (github.com/xel-framework/xel, commit 2d36c50f), by Xeltax; adapted for ROME VI, December 2026.
// Preview in an ordinary browser: index.html?demo (&cat=hair, &image=<address>). Made-up data; not part of the game.
'use strict';
(() => {
  const q = new URLSearchParams(location.search), $ = (id) => document.getElementById(id);
  document.body.style.background = q.get('image') ? `#445 url("${encodeURI(q.get('image'))}") center / cover` : 'linear-gradient(#8fb0cf, #c9b8a4 60%, #6d6a68)';
  const many = (n, make) => Array.from({ length: n }, (_, i) => ({ id: `o${i}`, ...make?.(i) }));
  const mixed = (a, b, k) => '#' + [1, 3, 5].map((i) => Math.round(parseInt(a.slice(i, i + 2), 16) * (1 - k) + parseInt(b.slice(i, i + 2), 16) * k).toString(16).padStart(2, '0')).join('');
  const skin = many(41, (i) => ({ color: i < 20 ? mixed('#f3d3bd', '#b57b55', i / 20) : mixed('#b57b55', '#3a2219', (i - 20) / 20) }));
  const dye = ['#15120f', '#2a1c14', '#43291a', '#5c3a22', '#77502f', '#916941', '#ad8753', '#c9a76c', '#e0c68f', '#efe0bd', '#7a2e1c', '#9c3f20', '#b85a2c', '#5a5a5c', '#8c8c8f', '#c9c9cc', '#ececee', '#324a7a', '#2f6d62', '#7b3f86', '#c25a8c', '#b02a32'];
  const dyes = many(dye.length, (i) => ({ color: dye[i] }));
  const thumbs = (q.get('thumbs') || '').split(',').filter(Boolean);
  const steps = (id, label, n, less, more) => ({ id, label, kind: 'steps', options: many(n), less, more });
  const catalogue = [
    { id: 'face', label: 'Face', icon: 'face', focus: 'face', parts: [{ id: 'face', label: 'Face', kind: 'tiles', options: many(116, (i) => ({ tag: ['young', 'adult', 'adult', 'old'][i % 4], thumb: thumbs[i] })) }] },
    { id: 'skin', label: 'Skin', icon: 'skin', focus: 'face', parts: [{ id: 'skin', label: 'Skin', kind: 'tones', options: skin }] },
    { id: 'hair', label: 'Hair', icon: 'hair', focus: 'face', parts: [{ id: 'hair', label: 'Hair', kind: 'tiles', none: true, options: many(59) }, { id: 'haircolor', label: 'Hair colour', kind: 'tones', options: dyes },
      { id: 'brows', label: 'Eyebrows', kind: 'tiles', options: many(10) }, { id: 'browscolor', label: 'Eyebrow colour', kind: 'tones', options: dyes }] },
    { id: 'beard', label: 'Beard', icon: 'beard', focus: 'face', parts: [{ id: 'beard', label: 'Beard', kind: 'tiles', none: true, options: many(32) }, { id: 'beardcolor', label: 'Beard colour', kind: 'tones', options: dyes }] },
    { id: 'body', label: 'Body', icon: 'body', focus: 'body', parts: [steps('weight', 'Weight', 8, 'Slim', 'Heavy'), steps('muscle', 'Muscle', 7, 'Soft', 'Strong'), steps('arms', 'Arms', 10, 'Thin', 'Thick'), steps('hips', 'Hips', 6, 'Low', 'High'), steps('thighs', 'Thighs', 3, 'Thin', 'Wide')] },
    { id: 'tattoo', label: 'Tattoos', icon: 'tattoo', focus: 'body', short: true, parts: ['Left arm', 'Right arm', 'Neck', 'Chest', 'Back', 'Left leg', 'Right leg'].map((l, i) => ({ id: `t${i}`, label: l, kind: 'tiles', none: true, options: many(5 + i) })) },
    { id: 'outfit', label: 'Outfit', icon: 'outfit', focus: 'body', parts: ['Top', 'Trousers', 'Shoes'].map((l, i) => ({ id: `c${i}`, label: l, kind: 'tiles', options: many(24) })) },
  ];
  const look = { face: 'o4', skin: 'o14', hair: 'o2', haircolor: 'o3', brows: 'o1', browscolor: 'o3', beard: 'o5', beardcolor: 'o3', weight: 'o3', muscle: 'o4', arms: 'o5', hips: 'o2', thighs: 'o1', c0: 'o2', c1: 'o0', c2: 'o5' };
  addEventListener('told', (e) => {
    console.log(e.detail.name, e.detail.body);
    if (e.detail.name === 'change' && e.detail.part === 'face') { postMessage({ action: 'look', waiting: 'face' }); setTimeout(() => postMessage({ action: 'look' }), 2500); }
  });
  postMessage({ action: 'open', catalogue, look, name: 'Nico Vale', ready: 'Enter the city' });
  if (q.get('cat')) setTimeout(() => document.querySelector(`#rail [data-id="${CSS.escape(q.get('cat'))}"]`)?.click(), 60);
})();
