// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The page of the `social` example's `--check`: the overlay's whole contract, each step told by a
// call the example waits for.

const post = (path, args) =>
    fetch(path, {
        method: 'POST',
        headers: { 'x-social-arguments': encodeURIComponent(JSON.stringify(args)) },
    });

const call = async (name, args = null) => {
    const answer = await post(`/api/${name}`, args);
    return [answer.status, await answer.json()];
};

/** The state is on the page: the frame after the next has drawn it. */
const drawn = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));

const show = async (open) => {
    document.body.classList.toggle('open', open);
    await drawn();
    await post('/host/shown', open);
};

const reaches = async (url) => {
    try {
        await fetch(url);
        return true;
    } catch {
        return false;
    }
};

const field = document.getElementById('field');
// One at a time, in the order typed.
let telling = Promise.resolve();
field.addEventListener('input', () => {
    const text = field.value;
    telling = telling.then(() => call('typed', text));
});

addEventListener('keydown', (event) => {
    if (event.key === 'Escape') void post('/host/close', null);
});
addEventListener('romevi-social', (event) => void show(event.detail.open));

(async () => {
    const [, said] = await call('hello', { text: 'é€ %' });
    await call('said', said);
    await call('said', await call('fails'));
    const changes = await (await fetch('/events?after=0')).json();
    await call('changed', changes.n);
    const others = [
        'https://frames.romevi/',
        'https://hud.s0123456789abcdef/index.html',
        'https://portal.romevi.net/api/v1/launcher/friends',
        'https://example.com/',
    ];
    const reached = [];
    for (const url of others) if (await reaches(url)) reached.push(url);
    await call('reached', reached);
})();
