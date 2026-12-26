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
