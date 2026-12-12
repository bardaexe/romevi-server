// The page side. It hears the server through 'message' events and calls it with fetch(), the
// same way a FiveM page talks to its client script; here the other end is server.lua.

const resource = GetParentResourceName();

function call(name, data) {
  return fetch(`https://${resource}/${name}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data || {}),
  }).then((response) => response.json());
}

const $ = (id) => document.getElementById(id);

window.addEventListener('message', (event) => {
  const data = event.data || {};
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

$('click').addEventListener('click', () => {
  call('click', { note: $('note').value }).then((answer) => {
    $('clicks').textContent = answer.clicks;
  });
});

$('close').addEventListener('click', () => call('close'));

document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !$('panel').hidden) call('close');
});

// Tell the server the page has loaded; messages sent before this are not heard.
call('ready').then((answer) => {
  $('name').textContent = answer.name;
  $('clicks').textContent = answer.clicks;
});
