// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The page side. The in-game function sends the balances the server keeps (dui:Send), each
// time the player opens the machine and after each deposit or withdrawal.

const dollars = (value) => `$${Number(value).toLocaleString('en-US')}`;

Nui.onMessage((data) => {
  document.getElementById('cash').textContent = dollars(data.cash);
  document.getElementById('bank').textContent = dollars(data.bank);
  document.getElementById('note').textContent = data.note || '';
});

// With H the player has the mouse on the page: its buttons do what E and R do. The page has the
// keyboard then too, and H or Escape gives everything back to the game.
for (const button of document.querySelectorAll('button')) {
  button.addEventListener('click', () => Nui.call('press', button.dataset.action));
}
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' || event.code === 'KeyH') Nui.call('leave');
});
