---
title: Pages (NUI)
description: Show an HTML page over each player's game, driven by the server script, and what the page may and may not do.
audience: developers
order: 8
section: In players' games
---

# Pages (NUI)

A resource can draw an HTML page over each player's game: a HUD, a menu, a shop, a chat. It is
FiveM's NUI with one difference: **the page's other end is the resource's server script.** The
page itself is written exactly as for FiveM.

## The manifest

```lua
server_script 'server.lua'

ui_page 'ui/index.html'
files {
    'ui/index.html',
    'ui/style.css',
    'ui/app.js',
    'ui/assets/**/*',          -- patterns: * inside one folder name, ** across folders
}
```

- [`ui_page`](ref:manifest/ui_page) names the page.
- With `ui_page`, [`files`](ref:manifest/files) may name files of any kind (HTML, CSS,
  JavaScript, images, fonts, sounds, videos) and patterns. The page itself need not be listed
  again.
- Server scripts and the manifest are never sent, whatever a pattern matches.
  `node_modules` and dot-folders are skipped.
- A page built by a bundler (Vite, webpack) ships its **built** folder:
  `ui_page 'ui/dist/index.html'` and `files { 'ui/dist/**/*' }`.

Players download each file once. Files are kept by their content, so a restart or an
unchanged file costs nothing, and a changed page costs only its changed files.

Limits: 16 MiB a file, 64 MiB and 2048 files a page, 256 MiB for all running pages together.

## The server side

| Function | What it does |
| --- | --- |
| [`SendNUIMessage(player, data)`](ref:function/SendNUIMessage) | The page gets `data` (a table) as a `message` event. `-1`: every player |
| [`SetNuiFocus(player, hasFocus, hasCursor)`](ref:function/SetNuiFocus) | The page gets the player's keyboard (the game gets none); with `hasCursor`, the mouse too |
| [`RegisterNUICallback(name, fn)`](ref:function/RegisterNUICallback) | What the page calls. `source` is the player; `cb(value)` answers, once |

```lua
-- server.lua
RegisterNUICallback('ready', function(_, cb)       -- the page has loaded
    local player = source
    cb({ name = GetPlayerName(player) })
end)

RegisterCommand('menu', function(player)
    SendNUIMessage(player, { action = 'open' })
    SetNuiFocus(player, true, true)
end, false)

RegisterNUICallback('close', function(_, cb)
    SetNuiFocus(source, false, false)
    cb('ok')
end)
```

`cb` may be called later, from a thread, if the answer takes time. A callback cannot `Wait`
itself: start a thread and answer from there.

## The page side

```js
// ui/app.js
window.addEventListener('message', (event) => {
  if (event.data.action === 'open') document.getElementById('menu').hidden = false;
});

function call(name, data) {
  return fetch(`https://${GetParentResourceName()}/${name}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data || {}),
  }).then((response) => response.json());
}

document.getElementById('close').addEventListener('click', () => {
  document.getElementById('menu').hidden = true;
  call('close');
});

// Tell the server the page has loaded; messages sent before this are not heard.
call('ready').then((answer) => console.log(answer.name));
```

As on FiveM: `GetParentResourceName()`, `fetch` and `XMLHttpRequest` (jQuery's `$.post`) to
`https://<resource>/<callback>` or `https://cfx-nui-<resource>/<callback>`, and
`nui://game/ui/jquery.js`.

**A page hears messages only once it has loaded.** Have it call a `ready` callback, as above,
and send from there.

A callback nobody registered answers 404, one whose handler fails 500, and a call is refused
while the resource is not running. A message is at most 256 KiB as JSON; a player whose game
stops taking messages loses the oldest. Callbacks are for what a player does (a click, a
form): at most 60 a second from one player.

## Focus

A page with the focus keeps it until the server takes it back. **Always give players a way
out**: a Close button and Escape, which call the server, which releases the focus:

```js
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') call('close');
});
```

A page can also be driven from inside the game, without the server: an
[in-game function](in-game-functions.md) has `SendNUIMessage`, `SetNuiFocus` and
`RegisterNUICallback` for its own player's page. That suits a HUD fed every frame.

## Looks

- Every page's background is **transparent**: leave `html` and `body` without one, and the
  game shows through. A page that shows nothing costs nothing to draw.
- The engine is [Servo](https://servo.org), not Chromium. Modern HTML, CSS and JavaScript
  work (Vue and jQuery pages do). A page that needs a Chromium-only feature may look
  different. Test in the game; a page's script errors are in the player's `framework.log`.

## Sites on the web: `ui_sites`

A page reaches **nothing on the web** unless its manifest lists the site. List each site the
page loads a library, a font or an image from:

```lua
ui_sites {
    'https://cdn.jsdelivr.net',
    'https://fonts.googleapis.com',
    'https://fonts.gstatic.com',
    'https://*.example.com',     -- example.com and every name under it
}
```

- Each entry is `https://` and a host name, with a port if not 443. No path, no `http://`, no
  address in digits, nothing on the player's own network.
- WebSockets (`wss://`) to a listed site work too.
- A request anywhere else fails as if the site were down, and the player's `framework.log`
  says `a page may not reach https://...`.

Better still, ship the file with the resource. It then costs players nothing after the first
download, and tells no third party who plays on your server.

## Sound and video

`<audio>`, `<video>` and WebAudio play, at the volume of the player's game and muted with it.
A page's sound stops when its resource stops.

| Kind | Plays |
| --- | --- |
| Video | WebM or MKV with VP8, VP9 or AV1, and Opus or Vorbis sound |
| Video, through Windows' decoder | MP4 with H.264 (8-bit 4:2:0, up to 4096 wide) and AAC sound |
| Sound | MP3, Ogg (Opus or Vorbis), Opus, FLAC, WAV, AAC (`.m4a`, `.aac`) |

ROME VI ships no patented codec: H.264 and AAC are decoded by Windows' own decoders. A Windows
without them (an N edition without the Media Feature Pack, some Wine and Proton setups) shows
no MP4 picture, and `canPlayType('video/mp4; codecs="avc1.64001F"')` answers `""` there.

WebM plays everywhere. Convert to it:

```sh
ffmpeg -i in.mp4 -c:v libvpx-vp9 -b:v 0 -crf 32 -c:a libopus out.webm
```

or offer both, and let the page pick one that plays:

```html
<video autoplay muted loop>
  <source src="intro.webm" type="video/webm">
  <source src="intro.mp4" type="video/mp4">
</video>
```

A video costs the player CPU time, most of it drawing the page (on an 8-thread PC, a 720p
video takes about 40 % of one core, 1080p 60 to 80 %): keep videos short and small. `loop`,
and `play()` after `ended`, work for every format.

## The sandbox

A page runs in a separate program beside the game, never inside it, and that program is
locked down. A page **cannot**:

- open a window or popup, leave for another address, or download a file;
- use the camera, the microphone, the player's position, notifications or gamepads;
- read the player's clipboard (copy and paste work between pages: they have a clipboard of
  their own);
- reach another resource's files, storage or callbacks;
- show `alert()` or `confirm()` (they show nothing).

A page's storage (`localStorage`, cookies, IndexedDB) is its own, one per server and
resource, kept while the game runs and never written to the player's disk.

On Linux and the Steam Deck (Wine or Proton) Windows' locks around the program are not
there; the engine's own rules above still hold. See [Security](security.md).

## Trust

A player can change their own page. **Treat what a callback sends as the player's word**, and
check it on the server: the price, the permission, the distance.

```lua
RegisterNUICallback('buy', function(data, cb)
    local player = source
    local item = Items[data.item]                  -- look it up; never trust a price from the page
    if not item then return cb({ ok = false }) end
    if not takeMoney(player, item.price) then return cb({ ok = false, reason = 'money' }) end
    giveItem(player, data.item)
    cb({ ok = true })
end)
```

## A complete example

`resources/[examples]/nui-demo` in the server package is a small page the server drives:
`ensure nui-demo`, join, and run `nui-demo <player id>` on the console.
