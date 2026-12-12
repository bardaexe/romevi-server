// The page side. The in-game function sends it 'message' events; its buttons call the game
// with fetch(), which answers them itself (RegisterNUICallback inside the in-game function).

const resource = GetParentResourceName();
const $ = (id) => document.getElementById(id);

function call(name, data) {
  return fetch(`https://${resource}/${name}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data || {}),
  }).then((response) => response.json());
}

window.addEventListener('message', (event) => {
  const data = event.data || {};
  if (data.action === 'title') {
    $('title').textContent = data.text;
  } else if (data.action === 'health') {
    $('health').textContent = data.value;
  } else if (data.action === 'where') {
    $('where').textContent = `${data.x.toFixed(0)}, ${data.y.toFixed(0)}, ${data.z.toFixed(0)}`;
  } else if (data.action === 'note') {
    $('note').textContent = data.text;
    $('note').hidden = !data.text;
  } else if (data.action === 'panel') {
    $('panel').hidden = !data.open;
    if (data.open) $('text').focus();
  }
});

$('ping').addEventListener('click', () => call('ping', { text: $('text').value }));
$('close').addEventListener('click', () => call('close'));
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') call('close');
});
