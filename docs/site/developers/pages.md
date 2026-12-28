---
title: Pages
description: Show an HTML page over each player's game, talk to it from the server script, and what the page may and may not do.
audience: developers
order: 15
section: In players' games
---

# Pages

A resource can draw an HTML page over each player's game: a HUD, a menu, a shop, a chat. The page
is ordinary HTML, CSS and JavaScript. **Its other end is the resource's server script**: the
server sends the page messages, and answers what the page calls.

For a prompt in the world, a plain list of items, a yes-or-no question or a notice, the game's
own UI may be all you need, with no page: see
[Interactions, menus and notices](interactions-and-menus.md). To draw a page on a sign or a
screen in the world instead, see [Pages in the world](world-pages.md). For a small HUD that is
always on, such as a speedometer, a game movie costs far less than a page: see
[Game movies](game-movies.md).

## The manifest

```toml
# manifest.toml
scripts = ["server.lua"]

ui_page = "ui/index.html"
files = [
    "ui/index.html",
    "ui/style.css",
    "ui/app.js",
    "ui/assets/**/*",
]
```

- [`ui_page`](ref:manifest/ui_page) names the page. It need not be listed in `files` again.
- With `ui_page`, [`files`](ref:manifest/files) may name files of any kind (HTML, CSS,
  JavaScript, images, fonts, sounds, videos) and patterns: `*` inside one folder name, `**`
  across folders.
- The scripts and the manifest are never sent, whatever a pattern matches. `node_modules` and
  dot-folders are skipped.
- A page built by a bundler ships its **built** folder: `ui_page = "ui/dist/index.html"` and
  `files = ["ui/dist/**/*"]`.
- A page's own files are relative paths. A page that wants a library ships it in `files`.

Players download each file once. Files are kept by their content, so a restart or an unchanged
file costs nothing, and a changed page costs only its changed files. A page downloads beside the
game's own traffic, never ahead of it: a large page does not delay the player's movement, your
server code's events or the page messages of pages already shown. A page appears once all of
its files are in.

Limits: 16 MiB a file, 64 MiB and 2048 files a page, 256 MiB for all running pages together.

## The server side

| Function | Returns | What it does |
| --- | --- | --- |
| [`Nui.Send(player, data)`](ref:function/Nui.Send) | `boolean` | Sends the player's page a message: its `Nui.onMessage` handler gets `data`. False when the player is not here. |
| [`Nui.SendAll(data)`](ref:function/Nui.SendAll) | | Sends it to the page of every player here now. |
| [`Nui.SetFocus(player, focus, cursor?)`](ref:function/Nui.SetFocus) | `boolean` | Gives the player's page their keyboard (the game gets none), their mouse (`cursor`) or both; `(player, false)` gives them back to the game (see [Focus](#focus)). |
| [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback) | `Handler` | Answers the page's `Nui.call(name, data)`: `fn(player, data)` gets the player whose page called and what it sent. What it returns is the answer. |
| [`Nui.OnFocusLost(fn)`](ref:hook/Nui.OnFocusLost) | `Handler` | `fn(player)`: the player took the keyboard and mouse back from this resource's page by holding Escape (see [Focus](#focus)). |

```lua
Command.Register('menu', function(player)
    if not player then return end
    Nui.Send(player, { action = 'open' })
    Nui.SetFocus(player, true, true)
end)

Nui.OnCallback('close', function(player)
    Nui.SetFocus(player, false)
    return true
end)
```

**Answering a call.** The handler of `Nui.OnCallback` answers by returning. It runs as a thread,
so it may wait (an HTTP request, a timer) before it answers. The answer is sent as JSON.

- Names are 1 to 64 letters, digits, `_`, `-`, `.`, `:` or `/`; a resource has at most 256.
- With two handlers for one name, the first to finish answers.
- A handler that fails, or whose answer is not JSON, answers the page with a failure, and its
  error is logged with the resource.

**Limiting a callback.** A page may call as often as it likes, up to the server's 60 calls a
second from one player, all resources together. Give a callback its own limit with
[`Nui.SetCallbackLimit(name, count, milliseconds)`](ref:function/Nui.SetCallbackLimit): each
player's page calls it at most `count` times in any `milliseconds`. A call past that never reaches
your handler; the page's promise rejects with status 429. `Nui.SetCallbackLimit(name)` lifts the
limit.

```lua
-- Each player buys at most 3 times a second, however fast their page clicks.
Nui.SetCallbackLimit('buy', 3, 1000)
```

[`Nui.SetCallbackSize(name, bytes)`](ref:function/Nui.SetCallbackSize) limits how much data one call
carries, as JSON. A call with more never reaches your handler either; the page's promise rejects
with status 413. A name no resource registered is answered with status 404.

```lua
Nui.SetCallbackSize('buy', 200)
```

**Messages.** A message is sent as JSON, up to 256 KiB: a table, a string, a number or a boolean.
Vectors become objects of their fields; an API object in it is an error (send its id). A player
whose game stops taking messages loses the oldest.

## The page side

A page has one object of ROME VI's, `Nui`. It is JavaScript, so its members are in JavaScript's
casing:

| Member | What it is |
| --- | --- |
| [`Nui.resource`](ref:page/resource) | The name of the resource whose page this is. |
| [`Nui.call(name, data?)`](ref:page/call) | Calls the resource's callback `name` with `data`; returns a promise of the answer, already parsed. |
| [`Nui.onMessage(fn)`](ref:page/onMessage) | `fn(data)` gets each message the resource sends, already parsed. Every handler given gets every message, in the order they were sent. |
| [`Nui.dui`](ref:page/dui) | `null` here; in a page drawn into the world, the number of its DUI (see [Pages in the world](world-pages.md)). |
| [`Nui.phone`](ref:page/phone) | `null` here; in an app on the game's phone, `home()` and `setFocus(focus, cursor?)` (see [The phone](phone.md)). |

```js
Nui.onMessage((data) => {
  if (data.action === 'open') document.getElementById('menu').hidden = false
})

document.getElementById('close').addEventListener('click', () => {
  document.getElementById('menu').hidden = true
  Nui.call('close')
})
```

`Nui.call` rejects with an `Error` whose `status` says why: 404 when the resource has no callback
of that name, 500 when its handler failed, 429 when the call was past the callback's limit. A call is refused while the resource is not running.

```js
Nui.call('buy', { item: 'water' })
  .then((answer) => console.log('bought:', answer.ok))
  .catch((error) => console.log('failed with status', error.status))
```

Callbacks are for what a player does (a click, a form): at most 60 a second from one player.

**Messages wait for the page.** What the server sends before the page has loaded and listens
(`Nui.onMessage`, or a `message` listener on `window`) is kept, and reaches it in order once it
does, so a page may be sent a message the moment it is shown. A page can also ask for what it
needs with `Nui.call` when it is ready, and the server answers:

```lua
Nui.OnCallback('ready', function(player)
    return { name = player.Name }
end)
```

```js
Nui.call('ready').then((answer) => {
  document.getElementById('name').textContent = answer.name
})
```

**Nothing is drawn over the loading screen.** A joining player's game keeps its loading screen
up until they stand at their spawn. Pages load and run during it, and get their messages, but they
are drawn, and get the keyboard and mouse, only once the loading screen is down; resources' menus
and notices open only then too. What a page shows before that is simply there when it appears. A
resource that holds the player's spawn for a screen of its own gets the loading screen taken down
for it once a page has the focus, or a camera of the resource shows.

## Focus

`Nui.SetFocus` gives a page one of three things:

| Call | The page has | The game keeps |
| --- | --- | --- |
| `Nui.SetFocus(player, true, true)` | The keyboard and the mouse, with a cursor | Nothing: a menu |
| `Nui.SetFocus(player, true)` | The keyboard | The mouse: the camera still turns |
| `Nui.SetFocus(player, false, true)` | The mouse, with a cursor | The keyboard and the pad: the player walks and drives |

`Nui.SetFocus(player, false)` gives everything back. With the mouse alone the camera rests, and
clicks and the wheel are the page's (they fire no weapon and change none), while the player's
keys still move them (a player whose ROME VI or game runtime is older than this may get no mouse or stand
still meanwhile): a map to point at, or a panel to click while driving. **For typing, give the
keyboard too**: with the mouse alone a text field on the page gets no keys.

A page with the focus keeps it until the server gives it back. **Always give players a way out**:
a Close button and Escape, which call the server, which gives the focus back:

```js
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') Nui.call('close')
})
```

A short press of Escape reaches the page like any other key. **Holding Escape for 5 seconds**
always takes the keyboard and mouse back from every page that has them (the mouse alone too), at once, whatever the
pages show: a page that took the focus and then failed to draw its menu cannot trap the player.
The pages stay shown; only the focus goes. The resource hears it with
[`Nui.OnFocusLost`](ref:hook/Nui.OnFocusLost), and should treat it as the player closing the
page:

```lua
Nui.OnFocusLost(function(player)
    Nui.Send(player, { action = 'close' })
end)
```

`Nui.Send` and `Nui.SetFocus` may come in either order: a field the page focuses when it hears
your message keeps the keys. When two pages were given the keyboard, the last one has it, and once
that one gives it back the one before has it again. A page given the mouse alone takes the clicks
and leaves the keyboard where it was.

**The player gets the keyboard and mouse back at once** when your resource stops, restarts or fails,
and when its page is not there (still loading, or left out because its script never returned).
Should the program that shows the pages hang, the player has them until it goes on; should it end,
the pages are loaded anew without them, and your resource hears `Nui.OnFocusLost`.

When a page lets go of the keyboard while a key is still down (it closed on Escape or Enter), the
game gets the keyboard back once that key is let go, so the key is not taken again by the game
(Escape would open its pause menu). Keys pressed meanwhile reach the game then.

A page [in the world](world-pages.md#mouse-and-keyboard) can have the focus too, by the same rules,
but not the mouse alone yet.

## From an in-game function

A page can also be driven from inside the game, without the server: an
[in-game function](in-game-functions.md) has the same group for its own player's page, with no
player argument. That suits a HUD fed every frame.

| Function | What it does |
| --- | --- |
| [`Nui.Send(data)`](ref:function/Nui.Send@ingame) | Sends the page a message. At most 256 messages and focus changes a frame, all together. |
| [`Nui.SetFocus(focus, cursor?)`](ref:function/Nui.SetFocus@ingame) | Gives the page the keyboard, the mouse (`cursor`) or both, as on the server; `(false)` gives them back. |
| [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback@ingame) | `fn(data)` answers the page's calls of that name in that game while the function runs. The first handler answers; it cannot wait. At most 64 names in one game. When the function ends, its handlers go, and the page's calls of that name reach the server again. |

```lua
local hud = InGameFunction(function()
    while true do
        Nui.Send({ time = Timer.Now() })
        Thread.Wait(1000)
    end
end)

Player.OnSpawned(function(player)
    hud:Run(player)
end)
```

## Looks

- Every page's background is **transparent**: leave `html` and `body` without one, and the game
  shows through. A page that shows nothing costs nothing to draw.
- The engine is [Servo](https://servo.org). Modern HTML, CSS and JavaScript work (Vue and jQuery
  pages do). A page that needs a feature only one browser has may look different. Test in the
  game; a page's script errors are in the player's debug log.

## How often a page is drawn

A page that moves (a CSS animation, a transition, `requestAnimationFrame`) is drawn with the frames the
player's game shows, frame generation counted: with each of them up to about 144 a second while the page has the
focus, and about 60 while the player plays, evenly spaced. When the player's PC is short of processor
time it is drawn less often, so that the game does not slow down. So move things by the time that has
passed and not by a fixed step a frame. A page on which nothing moves is not drawn again and costs
nothing, so hide what is not needed (`display: none`) and end animations nobody sees.

The mouse wheel scrolls smoothly by itself. A page that uses the wheel for something else calls
`preventDefault()` in its `wheel` listener, as in a browser.

## Sites on the web: `ui_sites`

A page reaches **nothing on the web** unless its manifest lists the site with
[`ui_sites`](ref:manifest/ui_sites). List each site the page loads a library, a font or an image
from:

```toml
# manifest.toml
ui_sites = [
    "https://example.com",
    "https://*.example.com",
]
```

- Each entry is `https://` and a host name, with a port if not 443. `https://*.example.com` is
  example.com and every name under it. No path, no `http://`, no address in digits, nothing on
  the player's own network.
- WebSockets (`wss://`) to a listed site work too.
- A listed site is reached only at addresses on the internet. If its name leads to the player's
  PC, their home network or a reserved address, the connection is refused when it is made (the
  page sees a network error, and the player's debug log counts the refused connections), on
  Windows and on Linux and the Steam Deck (tried on Windows only). Pages connect directly, never
  through a proxy; a VPN works as for any other program.
- While no page of a running resource lists a site the player allowed, the page program connects
  nowhere at all.
- A request anywhere else fails as if the site were down, and the player's debug log says
  `a page may not reach https://...`.
- **Each player decides, before they join.** Their launcher asks them about every site your resources
  list, with the reason your manifest gives (`permissions = { sites = "..." }`, see
  [Permissions](manifest.md#permissions)). A site they did not allow fails as above. They can take a yes
  back in the launcher at any time; the page is loaded again when that changes. A site you list while
  they are on your server is asked about at their next join. Nothing on the server can answer for them or
  see the answer, so build your page to work, or say what is missing, without its sites.

Better still, ship the file with the resource. It then costs players nothing after the first
download, and tells no third party who plays on your server.

## Sound and video

`<audio>`, `<video>` and WebAudio play, at the volume of the player's game and muted with it. A
page's sound stops when its resource stops.

| Kind | Plays |
| --- | --- |
| Video | WebM or MKV with VP8, VP9 or AV1, and Opus or Vorbis sound |
| Video, through Windows' decoder | MP4 with H.264 (8-bit 4:2:0, up to 4096 wide) and AAC sound |
| Video, through ROME VI's own decoder | MP4 with Motion JPEG (every frame a JPEG picture, up to 4096 wide), with AAC sound through Windows' decoder: its files are large |
| Sound | MP3, Ogg (Opus or Vorbis), Opus, FLAC, WAV, AAC (`.m4a`, `.aac`) |

ROME VI ships no patented codec: H.264 and AAC are decoded by Windows' own decoders. A Windows
without them (an N edition without the Media Feature Pack, some Wine and Proton setups) shows no
MP4 picture, and `canPlayType('video/mp4; codecs="avc1.64001F"')` answers `""` there.

Motion JPEG in MP4 needs nothing of the player's Windows for its picture. A [recording of a player's
game](recordings.md#without-an-h264-encoder) made on a PC without an H.264 encoder is in it, so a page can show it to
players. Its files are many times the size of H.264 or WebM for the same picture, so use it for such
recordings, not for video you make yourself. It was tried on Windows 11 only, never on Proton, Wine or a
Windows N edition. Web browsers outside the game do not play it.

WebM plays everywhere. Convert to it:

```text
ffmpeg -i in.mp4 -c:v libvpx-vp9 -b:v 0 -crf 32 -c:a libopus out.webm
```

or offer both, and let the page pick one that plays:

```html
<video autoplay muted loop>
  <source src="intro.webm" type="video/webm">
  <source src="intro.mp4" type="video/mp4">
</video>
```

A video costs the player CPU time, most of it drawing the page (on an 8-thread PC, a 720p video
takes about 40 % of one core, 1080p 60 to 80 %): keep videos short and small. `loop`, and
`play()` after `ended`, work for every format.

### Playing a sound from the server

A sound the server decides on (an alarm, a bell, a notice) is a file of the resource that the
page plays when the server says so. List the file under `files` in the manifest, and send the
page a message with [`Nui.Send`](ref:function/Nui.Send) (one player) or
[`Nui.SendAll`](ref:function/Nui.SendAll) (everyone):

```lua
Command.Register('bell', function()
    Nui.SendAll({ sound = 'bell.ogg', volume = 1.0 })
end, { restricted = true })
```

```js
Nui.onMessage((data) => {
  if (data.sound) {
    const audio = new Audio(data.sound);
    audio.volume = data.volume;
    audio.play();
  }
});
```

A sound at a place is the same page with its volume set from how far the player is. The server
knows every player's position, so it works the volume out and sends it a few times a second:

```lua
local ALARM_AT = Vector3(-990.0, -2700.0, 20.0)
-- Heard in full up close, fading to nothing at this many metres.
local HEARD_WITHIN = 60.0
-- How often each player's volume is sent, in milliseconds.
local VOLUME_EVERY_MS = 250

local ringing = false

Command.Register('alarm', function()
    ringing = not ringing
    Nui.SendAll({ alarm = ringing })
end, { restricted = true })

Timer.Every(VOLUME_EVERY_MS, function()
    if not ringing then return end
    for _, player in ipairs(Player.All()) do
        local at = player:GetPosition()
        if at then
            local volume = math.max(0, 1 - at:Distance(ALARM_AT) / HEARD_WITHIN)
            Nui.Send(player, { alarmVolume = volume })
        end
    end
end)
```

The page starts a looping `<audio>` on `alarm`, stops it when `alarm` is false, and sets its
`volume` from each `alarmVolume`. The game's own named sounds (its sound sets and banks) are not
usable from resources yet: which names exist, and whether a resource's call plays them, is not
known yet.

## The sandbox

A page runs in a separate program beside the game, never inside it, and that program is locked
down. A page **cannot**:

- open a window or popup, leave for another address, or download a file;
- use the camera, the microphone, the player's position, notifications or gamepads;
- read the player's clipboard (copy and paste work between pages: they have a clipboard of their
  own);
- reach another resource's files, storage or callbacks;
- show `alert()` or `confirm()` (they show nothing).

A page's storage (`localStorage`, cookies, IndexedDB) is its own, one per server and resource,
kept while the game runs and never written to the player's disk.

On Linux and the Steam Deck (Wine or Proton) Windows' locks around the program are not there; the
engine's own rules above still hold, and so does the program's check of every connection: pages
reach the internet only, never the player's PC or home network. See [Security](security.md).

## Trust

A player can change their own page. **Treat what a callback sends as the player's word**, and
check it on the server: the price, the permission, the distance.

```lua
local prices = { water = 5, bread = 10 }

Nui.OnCallback('buy', function(player, data)
    local price = type(data) == 'table' and prices[data.item]
    if not price then
        return { ok = false }
    end
    print(player.Name, 'buys', data.item, 'for', price)
    return { ok = true, price = price }
end)
```
