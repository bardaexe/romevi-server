// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The page side: the in-game function passes the keys on (dui:Send); the money moves on the
// server (Nui.call), with the player's own balances.

/** The amount one confirmation moves, in dollars. */
const STEP = 100;

const rows = Array.from(document.querySelectorAll('.row'));
let chosen = 0;

const show = (answer) => {
  if (answer && answer.ok) {
    document.getElementById('balances').textContent = `Cash $${answer.cash} · Bank $${answer.bank}`;
  }
};

const choose = (index) => {
  chosen = (index + rows.length) % rows.length;
  rows.forEach((row, at) => row.classList.toggle('chosen', at === chosen));
};

Nui.onMessage((data) => {
  if (data.key === 'UP') choose(chosen - 1);
  if (data.key === 'DOWN') choose(chosen + 1);
  if (data.key === 'RETURN') {
    Nui.call('move', { to: rows[chosen].dataset.to, amount: STEP }).then(show);
  }
});

choose(0);
Nui.call('balances', {}).then(show);
