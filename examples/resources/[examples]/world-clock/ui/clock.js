// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The page side. The in-game function sends the game's time every second (dui:Send); Nui.dui
// is the number of the DUI this page is drawn into.

const two = (value) => String(value).padStart(2, '0');

document.getElementById('label').textContent = `Game time · sign ${Nui.dui}`;

Nui.onMessage((data) => {
  const time = document.getElementById('time');
  time.innerHTML = `${two(data.hours)}<span class="colon">:</span>${two(data.minutes)}`;
});
