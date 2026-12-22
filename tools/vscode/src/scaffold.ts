// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The files of a new resource ("ROME VI: New Resource"): manifest.pluto and server.pluto.

export const MANIFEST_FILE = 'manifest.pluto';
export const SERVER_SCRIPT = 'server.pluto';

export interface ScaffoldOptions {
  name: string;
  /** With a page (ui_page) and its files. */
  page: boolean;
}

export function scaffold(options: ScaffoldOptions): Record<string, string> {
  const { name, page } = options;
  const files: Record<string, string> = {};
  files[MANIFEST_FILE] = [
    `-- ${name}: what it does, in a line.`,
    `description '${name}'`,
    '',
    `scripts { '${SERVER_SCRIPT}' }`,
    ...(page ? ['', "ui_page 'ui/index.html'", 'files {', "    'ui/index.html',", "    'ui/style.css',", "    'ui/app.js',", '}'] : []),
    '',
  ].join('\n');
  files[SERVER_SCRIPT] = [
    `-- ${name}: it runs on the server; players' games do what it tells them.`,
    '',
    `print('${name} is running')`,
    '',
    'Player.OnJoining(function(player)',
    "    print(player.Name .. ' joined')",
    'end)',
    '',
    ...(page
      ? [
          '-- The page: open it with a command, and hear it back.',
          `Command.Register('${name}', function(player)`,
          '    if not player then return end',
          "    Nui.Send(player, { action = 'open' })",
          '    Nui.SetFocus(player, true, true)',
          'end)',
          '',
          "Nui.OnCallback('close', function(player)",
          '    Nui.SetFocus(player, false)',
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
      '// The page: the server sends messages (Nui.Send) and the page calls back (Nui.OnCallback).',
      "const panel = document.getElementById('panel');",
      '',
      'Nui.onMessage((data) => {',
      "  if (data.action === 'open') panel.hidden = false;",
      '});',
      '',
      "document.getElementById('close').addEventListener('click', () => {",
      '  panel.hidden = true;',
      "  Nui.call('close', {});",
      '});',
      '',
    ].join('\n');
  }
  return files;
}
