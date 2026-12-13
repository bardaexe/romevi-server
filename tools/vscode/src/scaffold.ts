// The files of a new resource ("ROME VI: New Resource").

export interface ScaffoldOptions {
  name: string;
  /** With a page (ui_page) and its files. */
  page: boolean;
}

export function scaffold(options: ScaffoldOptions): Record<string, string> {
  const { name, page } = options;
  const files: Record<string, string> = {};
  files['manifest.lua'] = [
    `-- ${name}: what it does, in a line.`,
    "fx_version 'cerulean'",
    "game 'gta6'",
    '',
    `description '${name}'`,
    '',
    "server_script 'server.lua'",
    ...(page ? ['', "ui_page 'ui/index.html'", 'files {', "    'ui/index.html',", "    'ui/style.css',", "    'ui/app.js',", '}'] : []),
    '',
  ].join('\n');
  files['server.lua'] = [
    `-- ${name}: the server script. It runs on the server; players' games do what it tells them.`,
    '',
    `print('${name} is running')`,
    '',
    "-- A player joined: `source` is their server id. Keep it in a local: it changes with every event.",
    "AddEventHandler('playerJoining', function()",
    '    local player = source',
    "    print(('%s joined'):format(GetPlayerName(player)))",
    'end)',
    '',
    ...(page
      ? [
          '-- The page: open it with a command, and hear it back.',
          `RegisterCommand('${name}', function(player)`,
          "    SendNUIMessage(player, { action = 'open' })",
          '    SetNuiFocus(player, true, true)',
          'end, false)',
          '',
          "RegisterNUICallback('close', function(_, cb)",
          '    SetNuiFocus(source, false, false)',
          "    cb('ok')",
          'end)',
          '',
        ]
      : []),
  ].join('\n');
  if (page) {
    files['ui/index.html'] = [
      '<!DOCTYPE html>',
      '<html>',
      '<head>',
      '  <meta charset="utf-8">',
      '  <link rel="stylesheet" href="style.css">',
      '</head>',
      '<body>',
      '  <main id="panel" hidden>',
      `    <h1>${name}</h1>`,
      '    <button id="close">Close</button>',
      '  </main>',
      '  <script src="app.js"></script>',
      '</body>',
      '</html>',
      '',
    ].join('\n');
    files['ui/style.css'] = [
      'html, body { margin: 0; background: transparent; font-family: system-ui, sans-serif; }',
      '#panel { position: absolute; top: 40%; left: 50%; transform: translate(-50%, -50%); padding: 16px 24px; background: rgba(0, 0, 0, 0.75); color: #fff; border-radius: 8px; }',
      '',
    ].join('\n');
    files['ui/app.js'] = [
      '// The page: the server sends messages (SendNUIMessage) and the page calls back (RegisterNUICallback).',
      `const resource = '${name}';`,
      "const panel = document.getElementById('panel');",
      '',
      "window.addEventListener('message', (event) => {",
      "  if (event.data.action === 'open') panel.hidden = false;",
      '});',
      '',
      "document.getElementById('close').addEventListener('click', () => {",
      '  panel.hidden = true;',
      "  fetch(`https://${resource}/close`, { method: 'POST', body: '{}' });",
      '});',
      '',
    ].join('\n');
  }
  return files;
}
