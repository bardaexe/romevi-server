// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The page of the `pace` example: three squares whose colours are numbers (when the frame was
// made, where the pointer was, how far the list is scrolled), a panel that slides while A was
// pressed, and a list to scroll.

const ANIMATE = 65;
const LONG = 76;
const SERVERS = 200;
const ROWS = 400;
const SLIDE_PIXELS = 600;
const SLIDE_MILLISECONDS = 2000;

const square = (id) => document.getElementById(id).style;
const show = (id, number) => {
    const value = Math.round(number) & 0xffffff;
    square(id).backgroundColor = `rgb(${value >> 16}, ${(value >> 8) & 255}, ${value & 255})`;
};

const list = document.getElementById('list');
for (let row = 0; row < ROWS; row += 1) {
    const line = document.createElement('div');
    line.textContent = `Row ${row}: a friend, a server or a message`;
    list.append(line);
}
let long = false;
list.addEventListener('scroll', () => {
    if (!long) show('scrolled', list.scrollTop);
});

// The list as a page of servers has it: many parts in each row, and nothing else on the page changes
// while it scrolls.
const servers = () => {
    long = true;
    list.replaceChildren();
    list.classList.add('long');
    for (let row = 0; row < SERVERS; row += 1) {
        const server = document.createElement('article');
        const tags = ['Roleplay', 'English', 'Voice', 'Cars'].map((tag) => `<i>${tag}</i>`).join('');
        server.innerHTML = `<b></b><div><h2>Server ${row}</h2><p>What this server says of itself, in a line
            or two of words.</p><p>${tags}</p></div><em>${row * 3} / 512</em><button>Join</button>`;
        list.append(server);
    }
};

let animates = false;
const frame = () => {
    if (!animates) return;
    const now = Date.now();
    show('time', now);
    const share = (now % SLIDE_MILLISECONDS) / SLIDE_MILLISECONDS;
    square('moving').transform = `translateX(${share * SLIDE_PIXELS}px)`;
    requestAnimationFrame(frame);
};
addEventListener('keydown', (event) => {
    if (event.keyCode === LONG || event.key === 'l') servers();
    if (event.keyCode !== ANIMATE && event.key !== 'a') return;
    animates = !animates;
    if (animates) requestAnimationFrame(frame);
});
addEventListener('mousemove', (event) => show('pointer', event.clientX));

// As the player's overlay, the page says what it draws.
const told = async (open) => {
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    await fetch('/host/shown', {
        method: 'POST',
        headers: { 'x-social-arguments': encodeURIComponent(JSON.stringify(open)) },
    });
};
addEventListener('romevi-social', (event) => void told(event.detail.open));
