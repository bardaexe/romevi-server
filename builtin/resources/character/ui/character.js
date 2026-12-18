// SPDX-License-Identifier: LGPL-3.0-or-later
// From XEL's xel_character, ui/character.js (github.com/xel-framework/xel, commit 2d36c50f), by Xeltax; adapted for ROME VI, December 2026.
// The screen where a character gets a face. It knows nothing of the game: the resource's server
// script says what there is to choose, and hears what was chosen (`Nui.call`, `Nui.onMessage`).
//
// To the page:    {action: 'open', catalogue, look, name, sub, strings, theme, ready, bodies, body}
//                 {action: 'look', look, waiting}   what the character wears now; waiting: a part being made
//                 {action: 'said', text}           a line for the player (a look that was not made)
//                 {action: 'close'}
// From the page:  ready   change {look, part}   turn {by}   zoom {by}   focus {on}   before {on}
//                 body {id}   done {look}
//
// catalogue: [{id, label, icon, focus, short, random, parts: [{id, label, kind, none, options, ids, made, colors, palette}]}]
//   kind 'tiles': options {id, label, thumb, tag}    'tones': {id, color}    'steps': {id}, in order
//   A part of kind 'tones' after a 'tiles' one is its colour. A part may have {sheet: {src, cols, rows}}: one
//   picture with all its thumbnails, and then each option {at}: which one is its own, from 0.
//   More options may come short, after `options`: `ids` eight hex digits each; `made` one letter each, the
//   body the style was made for (o this one, x the other: tags 'own' and 'other'); `colors` one digit each,
//   1 for palette[0] and so on (a space: none).
// look: {part id: option id}; a part left out wears nothing.
'use strict';

(() => {
  const $ = (id) => document.getElementById(id);
  const STRINGS = {
    all: 'All', none: 'None', undo: 'Undo', random: 'Random', before: 'Before', done: 'Done', random_this: 'Random {what}',
    turn: 'Turn', zoom: 'Zoom', drag: 'Drag', wheel: 'Wheel', shaping: 'Shaping the face', coloring: 'Putting the colour on', choose: 'Choose', step: '{n} of {max}',
    less: 'Less', more: 'More', tag_young: 'Young', tag_adult: 'Adult', tag_old: 'Older', title: 'New character',
    tag_own: 'This body', tag_other: 'Other body',
  };
  const MADE = { o: 'own', x: 'other' };
  const ID_DIGITS = 8;
  let s = STRINGS, catalogue = [], look = {}, first = {}, past = [], waiting = null;
  let cat = null, tab = null, tag = null, open = false;

  const t = (key, vars = {}) => (s[key] ?? key).replace(/\{(\w+)\}/g, (all, name) => vars[name] ?? all);
  const list = (value) => (Array.isArray(value) ? value.filter((v) => v && typeof v === 'object') : []); // Luau's empty table is {}
  const nui = typeof Nui === 'object' && Nui !== null && typeof Nui.call === 'function' ? Nui : null;
  function tell(name, body) {
    if (nui) Promise.resolve(nui.call(name, body ?? {})).catch(() => {});
    else window.dispatchEvent(new CustomEvent('told', { detail: { name, body } }));
  }

  function h(tag_, props = {}, ...kids) {
    const el = document.createElement(tag_);
    for (const [k, v] of Object.entries(props)) {
      if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
      else if (v === true) el.setAttribute(k, '');
      else if (v !== false && v !== null && v !== undefined) el.setAttribute(k, v);
    }
    el.append(...kids.flat().filter((k) => k !== null && k !== undefined && k !== false));
    return el;
  }
  function icon(name) {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('class', 'icon'); svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    path.setAttribute('d', ICONS[name] ?? ICONS.face); path.setAttribute('fill-rule', 'evenodd');
    svg.append(path);
    return svg;
  }
  const HEX = /^#[0-9a-f]{6}$/i;
  function painted(el, color) { el.style.setProperty('--c', HEX.test(color) ? color : '#777'); return el; } // never into the markup

  const mains = (c) => c.parts.filter((p, i) => !colourOf(c, i));
  const colourOf = (c, i) => c.parts[i].kind === 'tones' && i > 0 && c.parts[i - 1].kind === 'tiles';
  const colour = (c, part) => { const i = c.parts.indexOf(part) + 1; return c.parts[i] && colourOf(c, i) ? c.parts[i] : null; };
  const option = (part) => part.options.find((o) => o.id === look[part.id]) ?? null;
  const label = (part, o) => o.label || `${(o.n ?? part.options.indexOf(o)) + 1}`;

  // ---------------------------------------------------------------- changes

  function set(changes, part) {
    const next = { ...look };
    for (const [k, v] of Object.entries(changes)) { if (v === null) delete next[k]; else next[k] = v; }
    if (JSON.stringify(next) === JSON.stringify(look)) return;
    past.push(look);
    if (past.length > 60) past.shift();
    look = next;
    tell('change', { look, part });
    paint();
  }
  function undo() {
    if (!past.length) return;
    look = past.pop();
    tell('change', { look, part: null });
    paint();
  }
  // Someone plausible, not a circus: what can be left out mostly is.
  function random(cats) {
    const changes = {};
    for (const c of cats) for (const p of c.parts) {
      if (!p.options.length || p.random === false) continue;
      const pool = p.options.some((o) => o.tag !== 'other') ? p.options.filter((o) => o.tag !== 'other') : p.options; // styles of this body
      changes[p.id] = p.none && Math.random() < 0.6 ? null : pool[Math.floor(Math.random() * pool.length)].id;
    }
    set(changes, null);
  }

  // ---------------------------------------------------------------- drawing

  function choice(part, o, extra) {
    const on = () => (o ? look[part.id] === o.id : look[part.id] === undefined);
    const b = extra(h('button', { 'aria-pressed': 'false', title: o ? label(part, o) : t('none'), onclick: () => set({ [part.id]: o ? o.id : null }, part.id) }));
    b.sync = () => { b.setAttribute('aria-pressed', String(on())); b.toggleAttribute('data-waiting', Boolean(waiting === part.id && on())); };
    b.sync();
    return b;
  }
  function piece({ src, cols, rows }, at) {
    const el = h('i', { class: 'thumb' });
    el.style.backgroundImage = `url("${encodeURI(String(src))}")`;
    el.style.backgroundSize = `${cols * 100}% ${rows * 100}%`;
    el.style.backgroundPosition = `${cols > 1 ? (at % cols) / (cols - 1) * 100 : 0}% ${rows > 1 ? Math.floor(at / cols) / (rows - 1) * 100 : 0}%`;
    return el;
  }
  const tile = (part, o) => choice(part, o, (b) => {
    b.className = 'tile';
    if (part.sheet && Number.isInteger(o?.at)) b.append(piece(part.sheet, o.at));
    else if (o?.thumb) b.append(h('img', { src: o.thumb, alt: '', loading: 'lazy', draggable: 'false', onerror: (e) => e.target.replaceWith(icon(cat.icon)) }));
    else b.append(icon(o ? cat.icon : 'none'));
    b.append(h('span', { class: 'name' }, o ? label(part, o) : t('none')));
    return b;
  });
  const tones = (part) => h('div', { class: 'tones' }, part.options.map((o) => choice(part, o, (b) => {
    b.className = 'tone'; painted(b, o.color); b.append(icon('check')); return b;
  })));

  function measure(part) {
    const value = h('span', { class: 'value' });
    const bars = part.options.map((o) => h('button', { 'aria-pressed': 'false', 'data-id': o.id }));
    const steps = h('div', { class: 'steps' }, bars);
    const pick = (e) => { const b = document.elementFromPoint(e.clientX, steps.getBoundingClientRect().top + 4)?.closest('.steps button'); if (b && steps.contains(b)) set({ [part.id]: b.dataset.id }, part.id); };
    let held = false;
    steps.addEventListener('pointerdown', (e) => { held = true; steps.setPointerCapture(e.pointerId); pick(e); });
    steps.addEventListener('pointermove', (e) => { if (held) pick(e); });
    for (const end of ['pointerup', 'pointercancel']) steps.addEventListener(end, () => { held = false; });
    steps.addEventListener('click', (e) => { if (e.detail === 0 && e.target.dataset.id) set({ [part.id]: e.target.dataset.id }, part.id); }); // the keyboard
    const el = h('div', { class: 'measure' }, h('span', {}, part.label), value, steps, h('div', { class: 'ends' }, h('span', {}, part.less || t('less')), h('span', {}, part.more || t('more'))));
    el.sync = () => {
      const at = part.options.findIndex((o) => o.id === look[part.id]);
      value.textContent = at < 0 ? '' : t('step', { n: at + 1, max: part.options.length });
      bars.forEach((b, i) => { b.toggleAttribute('data-on', i < at); b.setAttribute('aria-pressed', String(i === at)); });
    };
    el.sync();
    return el;
  }

  function show(c, part) {
    const moved = c !== cat;
    cat = c;
    const ms = mains(c);
    const stepped = ms.length > 0 && ms.every((p) => p.kind === 'steps');
    tab = part && ms.includes(part) ? part : ms[0];
    tag = null;
    $('title').textContent = c.label;
    $('tabs').replaceChildren(...(stepped || ms.length < 2 ? [] : ms.map((p) => h('button', { class: 'chip', role: 'tab', 'aria-selected': String(p === tab), onclick: () => show(c, p) }, p.label))));
    if (moved) tell('focus', { on: c.focus || 'face' });
    fill(stepped ? ms : null);
    const col = !stepped && colour(c, tab);
    $('extras').replaceChildren(...(col ? [h('div', { class: 'extra' }, h('h3', {}, col.label), tones(col))] : []));
    for (const b of $('rail').children) b.setAttribute('aria-current', String(b.dataset.id === c.id));
    sync();
  }

  function fill(measures) {
    const box = $('scroll');
    box.scrollTop = 0;
    if (measures) {
      $('chips').replaceChildren();
      $('count').textContent = '';
      box.replaceChildren(h('div', { class: 'measures' }, measures.map(measure)));
      return;
    }
    const tags = ['young', 'adult', 'old', ...new Set(tab.options.map((o) => o.tag))].filter((x, i, all) => x && all.indexOf(x) === i && tab.options.some((o) => o.tag === x));
    const shown = tab.options.filter((o) => !tag || o.tag === tag);
    $('chips').replaceChildren(...(tags.length < 2 ? [] : [null, ...tags].map((x) => h('button', { class: 'chip', 'aria-pressed': String(x === tag), onclick: () => { tag = x; fill(null); } },
      x ? t(`tag_${x}`) : t('all'), h('small', {}, String(x ? tab.options.filter((o) => o.tag === x).length : tab.options.length))))));
    $('count').textContent = String(shown.length);
    box.replaceChildren(tab.kind === 'tones' ? tones(tab) : h('div', { class: 'tiles' }, tab.none ? tile(tab, null) : null, shown.map((o) => tile(tab, o))));
    const at = box.querySelector('[aria-pressed="true"]');
    if (at) box.scrollTop = Math.max(0, at.offsetTop - box.offsetTop - box.clientHeight / 2);
  }

  function sync() {
    for (const el of document.querySelectorAll('#scroll button, #scroll .measure, #extras button')) el.sync?.();
  }

  function paint() {
    sync();
    for (const b of $('rail').children) {
      const c = catalogue.find((x) => x.id === b.dataset.id);
      b.toggleAttribute('data-changed', c.parts.some((p) => look[p.id] !== first[p.id]));
    }
    const line = (what, value, dot, go) => h('li', {}, h('button', { onclick: go }, h('span', { class: 'what' }, what),
      h('span', { class: 'value' }, value, dot ? painted(h('i', { class: 'dot' }), dot) : null)));
    $('chosen').replaceChildren(...catalogue.flatMap((c) => {
      // Many small places, as tattoos: one line that counts them.
      if (c.short) { const n = c.parts.filter((p) => look[p.id] !== undefined).length; return [line(c.label, n ? String(n) : t('none'), null, () => show(c))]; }
      return mains(c).filter((p) => p.kind !== 'steps').map((p) => {
        const o = option(p), col = colour(c, p);
        return line(p.label, p.kind === 'tones' ? null : o ? label(p, o) : t('none'), o && (p.kind === 'tones' ? o.color : col && option(col)?.color), () => show(c, p));
      });
    }));
    $('undo').disabled = !past.length;
    $('wait').hidden = !waiting;
    $('wait').textContent = t(/color$/.test(waiting ?? '') ? 'coloring' : 'shaping');
    $('done').disabled = Boolean(waiting);
  }

  // ---------------------------------------------------------------- the character: turn, come closer

  const stage = $('stage');
  let turning = null, turned = 0, queued = false;
  stage.addEventListener('pointerdown', (e) => { turning = e.clientX; stage.setPointerCapture(e.pointerId); stage.classList.add('turning'); });
  stage.addEventListener('pointermove', (e) => {
    if (turning === null) return;
    turned += (e.clientX - turning) / window.innerHeight * 240; // degrees
    turning = e.clientX;
    if (!queued) { queued = true; setTimeout(() => { queued = false; tell('turn', { by: turned }); turned = 0; }, 33); }
  });
  for (const end of ['pointerup', 'pointercancel']) stage.addEventListener(end, () => { turning = null; stage.classList.remove('turning'); });
  stage.addEventListener('wheel', (e) => tell('zoom', { by: Math.sign(e.deltaY) }), { passive: true });

  function before(on) {
    if ($('creator').hasAttribute('data-before') === on) return;
    $('creator').toggleAttribute('data-before', on);
    $('before').toggleAttribute('data-held', on);
    tell('before', { on });
  }
  addEventListener('pointerup', () => before(false));
  addEventListener('blur', () => before(false));
  addEventListener('keydown', (e) => { if (open && e.ctrlKey && e.key.toLowerCase() === 'z') { e.preventDefault(); undo(); } });

  // ---------------------------------------------------------------- messages

  // A part's short options, as options.
  function unpacked(p) {
    const ids = typeof p.ids === 'string' ? p.ids : '', made = typeof p.made === 'string' ? p.made : '';
    const colors = typeof p.colors === 'string' ? p.colors : '', palette = Array.isArray(p.palette) ? p.palette : [];
    const out = [];
    for (let i = 0; i + ID_DIGITS <= ids.length; i += ID_DIGITS) {
      const at = i / ID_DIGITS, o = { id: ids.slice(i, i + ID_DIGITS) };
      if (MADE[made[at]]) o.tag = MADE[made[at]];
      const color = palette[Number(colors[at]) - 1];
      if (color) o.color = color;
      out.push(o);
    }
    return out;
  }
  const numbered = (options) => options.map((o, n) => ({ ...o, n }));

  function start(m) {
    s = { ...STRINGS, ...(m.strings && typeof m.strings === 'object' ? m.strings : {}) };
    catalogue = list(m.catalogue).map((c) => ({ ...c, parts: list(c.parts).map((p) => ({ ...p, options: numbered([...list(p.options), ...unpacked(p)]) })).filter((p) => p.options.length) })).filter((c) => c.parts.length);
    look = { ...(m.look ?? {}) }; first = { ...look }; past = []; waiting = null; cat = null;
    for (const name of ['accent', 'surface']) if (HEX.test(m.theme?.[name])) document.documentElement.style.setProperty(`--${name}`, m.theme[name]);
    if (!catalogue.length) return;
    $('who').textContent = m.name || t('title');
    $('sub').textContent = m.sub || '';
    $('rail').replaceChildren(...catalogue.map((c) => h('button', { 'data-id': c.id, onclick: () => show(c) }, icon(c.icon), c.label)));
    $('tools').replaceChildren(
      h('button', { id: 'undo', onclick: undo }, icon('undo'), t('undo')),
      h('button', { id: 'random', title: t('random'), onclick: (e) => random(e.shiftKey && cat ? [cat] : catalogue.filter((c) => c.random !== false)) }, icon('dice'), t('random')),
      h('button', { id: 'before', onpointerdown: () => before(true) }, icon('before'), t('before')),
      ...list(m.bodies).map((b) => h('button', { class: 'body', 'data-held': b.id === m.body ? '' : null, onclick: () => { if (b.id !== m.body) tell('body', { id: b.id }); } }, b.label)));
    $('done').textContent = m.ready || t('done');
    $('done').onclick = () => tell('done', { look });
    $('hints').replaceChildren(h('span', {}, t('turn'), h('b', {}, t('drag'))), h('span', {}, t('zoom'), h('b', {}, t('wheel'))));
    $('creator').hidden = false;
    open = true;
    show(catalogue[0]);
    paint();
  }

  function hear(m) {
    if (!m || typeof m !== 'object') return;
    if (m.action === 'open') start(m);
    else if (m.action === 'close') { open = false; before(false); $('creator').hidden = true; }
    else if (m.action === 'look' && open) {
      if (m.look && typeof m.look === 'object') look = { ...m.look };
      waiting = m.waiting || null;
      paint();
    } else if (m.action === 'said' && open) $('sub').textContent = typeof m.text === 'string' ? m.text : '';
  }

  if (nui) {
    nui.onMessage(hear);
    tell('ready', {});
  } else {
    addEventListener('message', (e) => hear(e.data));
    if (new URLSearchParams(location.search).has('demo')) document.head.append(h('script', { src: 'demo.js' }));
  }
})();
