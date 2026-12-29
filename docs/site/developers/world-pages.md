---
title: Pages in the world
description: Draw a resource's HTML page on a sign or a screen in the world, from an in-game function, and keep it up to date.
audience: developers
order: 16
section: In players' games
---

# Pages in the world

A resource can draw an HTML page **into the world**: on a sign, a screen on a wall, a board
over a door. (For something always on over the screen, a game movie costs less: see
[Game movies](game-movies.md).) The page is a page like the one over the screen (see [Pages](pages.md)): ordinary
HTML, CSS and JavaScript, with its own animations and scripts. An in-game function puts it on a
flat surface in the player's world and sends it messages.

Such a page is called a DUI. Each player's game draws its own copy.

## The manifest

```toml
# manifest.toml
scripts = ["server.lua"]

dui_pages = ["ui/clock.html"]
files = [
    "ui/clock.html",
    "ui/clock.css",
    "ui/clock.js",
]
```

- [`dui_pages`](ref:manifest/dui_pages) names the pages an in-game function may
  draw into the world, up to 32. They need not be listed in `files` again.
- Their files go in [`files`](ref:manifest/files), as a page's do: files of any kind, and
  patterns. A resource can have `ui_page` and `dui_pages` together, or only `dui_pages`.
- [`ui_sites`](ref:manifest/ui_sites) holds for them too.

## In an in-game function

| Call | Returns | What it does |
| --- | --- | --- |
| [`Dui.Create(page, options?)`](ref:function/Dui.Create) | `Dui` | Loads one of the resource's `dui_pages` into a picture of its own. |
| [`dui:AddQuad(name, options)`](ref:method/Dui:AddQuad) | `boolean` | Shows it on a flat rectangle in the world; the same name again moves that one. |
| [`dui:Send(data)`](ref:method/Dui:Send) | `boolean` | Sends the page a message: its `Nui.onMessage` handler gets `data`. |
| [`dui:SetFocus(focus, cursor?)`](ref:method/Dui:SetFocus) | `boolean` | Gives the page the player's keyboard, and with `cursor` the mouse (see [Mouse and keyboard](#mouse-and-keyboard)). |
| [`dui:HasFocus()`](ref:method/Dui:HasFocus) | `boolean` | Whether the page has them now. |
| [`dui:Delete()`](ref:method/Dui:Delete) | `boolean` | Removes it from the world and unloads its page. |
| [`dui.Id`](ref:property/Dui.Id), [`dui.Page`](ref:property/Dui.Page), [`dui.Width`](ref:property/Dui.Width), [`dui.Height`](ref:property/Dui.Height) | | Its number, its page and its size in pixels. |

`Dui.Create` options:

- `width` and `height`: the page's size in pixels, 64 to 1920 wide and 64 to 1080 high; 1280 by
  720 when not given. The page is laid out at this size, as in a browser window of that size.
- `transparent`: `true` lets the world show through where the page draws nothing. By default
  the page is opaque, black behind its content, like a screen.
- `fps`: how many times a second the page is drawn, 5 to 60; 30 by default. A page that does
  not change is not drawn again, whatever its `fps`.

A page that nobody can see (none of its surfaces is in sight or near enough to be drawn, for 2
seconds) is drawn about once a second, whatever its `fps`, and at its `fps` again as soon as it
comes into view: its picture catches up within a frame or two. Its scripts, timers, messages and
sound run on as before; what runs with each picture (`requestAnimationFrame` callbacks, CSS
animations) runs about once a second meanwhile. A page on the phone's screen or on a model's
screen, and a page with the player's keyboard or mouse, always counts as seen.

`dui:AddQuad` options:

- `position`: the rectangle's centre, a `Vector3`.
- `rotation`: how it is turned, in degrees, as an entity is: pitch, roll and heading (x, y and
  z). With none it stands upright and its page faces north; a heading of 90 faces west, -90
  east.
- `width` and `height`: its size in metres. Give it the page's own proportions (512 by 256
  pixels on 4 by 2 metres), or the page is stretched.

A DUI belongs to the run of the in-game function that made it: it goes when that run ends, when
the resource stops, and with `dui:Delete()`. So a function that shows a sign keeps running while
the sign should stay, with `Thread.Wait`.

## A clock on a sign

The in-game function makes the sign once, then sends it the game's time every second:

```lua
local Clock = InGameFunction(function()
    local clock = Dui.Create('ui/clock.html', { width = 512, height = 256 })
    clock:AddQuad('sign', {
        position = Vector3(-998.0, -2700.0, 22.5),
        rotation = Vector3(0.0, 0.0, -90.0),
        width = 4.0, height = 2.0,
    })
    while true do
        clock:Send({
            hours = Native.Clock.GET_CLOCK_HOURS(),
            minutes = Native.Clock.GET_CLOCK_MINUTES(),
        })
        Thread.Wait(1000)
    end
end)

Clock:RunForAll()
```

The page listens as any page does:

```js
Nui.onMessage((data) => {
  document.getElementById('time').textContent =
    String(data.hours).padStart(2, '0') + ':' + String(data.minutes).padStart(2, '0')
})
```

The package's example resources include this one as `world-clock`.

## Mouse and keyboard

A player can use a page in the world with the mouse and the keyboard, where it stands.
[`dui:SetFocus(true, true)`](ref:method/Dui:SetFocus) gives it both, as `Nui.SetFocus` does for the
page over the screen:

```lua
local Screen = InGameFunction(function(position)
    local page = Dui.Create('ui/screen.html')
    page:AddQuad('front', { position = position, width = 3.2, height = 1.8 })
    Server.OnMessage(function(message)
        if message.close then page:SetFocus(false) end
    end)
    while true do
        local here = Native.Entity.GET_ENTITY_COORDS(Native.Player.PLAYER_PED_ID(), true)
        if Key.WasPressed('H') and (here - position):Length() <= 4.0 then
            page:SetFocus(true, true)
        end
        Thread.Wait(0)
    end
end)

local runs = Screen:RunForAll(Vector3(-990.0, -2700.0, 24.0))

-- The page has the keyboard now, so the page says when the player wants to leave.
Nui.OnCallback('close', function(player)
    local run = runs:GetTask(player)
    if run then run:Send({ close = true }) end
end)
```

```js
document.getElementById('buy').addEventListener('click', () => Nui.call('buy'))
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') Nui.call('close')
})
```

- **With the cursor** the camera rests, clicks fire no weapon, and the page gets what the mouse does
  at the spot under the cursor: hovering, clicks, the right button, dragging and the wheel. It is
  exact on a page that leans, is turned or is seen from the side.
- **Beside the page** the mouse does nothing: nothing is hovered, and a press there is not the
  page's. A drag that began on the page goes on at its edge until the button is let go.
- **Without the cursor** (`dui:SetFocus(true)`) the page has only the keyboard, and the mouse still
  turns the camera.
- **Not the mouse alone**: a page over the screen can have the mouse while the player keeps the
  keyboard ([Focus](pages.md#focus)), a page in the world cannot yet. `dui:SetFocus(false, true)`
  gives everything back, as `dui:SetFocus(false)` does.
- **The keyboard** is the page's: text goes into its fields, and
  [`Key.WasPressed`](ref:function/Key.WasPressed@ingame) sees nothing meanwhile. So the page itself
  needs a way out, as above.
- **What stands in front of the page does not stop the mouse**, although it hides the page: the
  player's own body often covers a part of the screen they stand at, and a button there still
  works. Give a page buttons that light up under the cursor, so that players see where they are.
- The same page on both sides of a sign is two surfaces, one turned by 180 degrees: the mouse works
  on the side the player sees.
- A page on [the phone's screen](#on-the-phones-screen) or on
  [a model's own screen](#on-a-models-own-screen) cannot have the focus: `dui:SetFocus` raises
  there. Read the keys in the function and send them to the page.

**One page has the focus at a time**, over all resources and the pages over the screen. The one
given it last has it, and once that one gives it back, the one before has it again: a chat opened
while the player uses a screen in the world takes the keyboard, and the screen has it again when the
chat closes.

**The player always gets out.** The focus ends by itself:

- when the player holds Escape for 5 seconds,
- when the player dies,
- when the page was not in sight, or farther than 60 metres, for 2 seconds,
- when the DUI is deleted, its function's run ends, its resource stops, or the connection is lost.

[`dui:HasFocus()`](ref:method/Dui:HasFocus) says so from the next frame on. After such an end,
`dui:SetFocus(true)` is not heard until no call came for half a second: call it when the player
presses a key, not in every frame. How near the player must stand is yours to check, on the server
too for everything of worth.

While a page has the focus, the game's idle camera, which circles a player who does nothing, stays
away, so the page is not lost from sight.

## On the phone's screen

For an app on the phone use [`phone:AddApp`](ref:method/PlayerPhone:AddApp) with a `page`: the phone's
buttons, the way back and the clean-up are done for you (see [The phone](phone.md)). What follows is
for a page that takes the place of the whole phone.

A DUI can also be shown on the game phone's own screen, in place of the game's screen, on every
phone. [`dui:SetOnPhone(true)`](ref:method/Dui:SetOnPhone) puts it there from the next time the
player takes the phone out; `false`, `dui:Delete()` or the end of the run gives the screen back
from the next time after that.

- The DUI is 512 by 1024 pixels: the phone's screen is twice as tall as it is wide, and the page
  fills it. Another size raises.
- One DUI is on the phone at a time. Another of the same resource replaces it; another
  resource's raises until the screen is free again.
- While the page is on the screen, the phone under it opens none of its apps (the player cannot
  see them): the resource's in-game function decides what the phone's keys do, and passes them
  on to the page.

```lua
local PhoneScreen = InGameFunction(function()
    local screen = Dui.Create('ui/phone.html', { width = 512, height = 1024 })
    screen:SetOnPhone(true)
    while true do
        for _, key in ipairs({ 'UP', 'DOWN', 'LEFT', 'RIGHT', 'RETURN', 'BACK' }) do
            if Key.WasPressed(key) then
                screen:Send({ key = key })
            end
        end
        Thread.Wait(0)
    end
end)

PhoneScreen:RunForAll()
```

The page hears each key in its `Nui.onMessage` handler. The page on the phone's screen is new
and still needs checking in the game.

### A stock app under the page

The page can keep one of the phone's stock apps ready under it, such as the game's camera, for
a camera app that shows its own buttons:

- [`dui:SetPhoneApp('camera')`](ref:method/Dui:SetPhoneApp) keeps that app selected on the
  hidden home screen. It still does not open on its own.
- [`dui:OpenPhoneApp()`](ref:method/Dui:OpenPhoneApp) lets the player's next Enter open it. While
  it is open the phone works as usual; when it goes back to its home screen, or the phone is put
  away, the phone is held under the page again, and the next opening needs `dui:OpenPhoneApp`
  again.
- Both need the DUI on the phone's screen; the kept app goes when the DUI leaves it. The server
  hears the app open as `Phone.OnAppOpened` with its word (`'camera'`).

```lua
local CameraApp = InGameFunction(function()
    local screen = Dui.Create('ui/camera.html', { width = 512, height = 1024 })
    screen:SetOnPhone(true)
    screen:SetPhoneApp('camera')
    while true do
        if Key.WasPressed('E') then
            screen:OpenPhoneApp()
        end
        Thread.Wait(0)
    end
end)

CameraApp:RunForAll()
```

The stock app under the page is new and still needs checking in the game.

## On a model's own screen

Many of the game's props draw a screen of their own while the game uses them: the glass of a
cash machine during a visit, for one. A DUI can be shown on such a screen in place of what the
game draws there. [`dui:SetOnModelScreen(models)`](ref:method/Dui:SetOnModelScreen) names the
models, and from the next time the game puts a screen on a prop of one of them, that screen shows
the page. Which models carry a screen, and which machines the game's own cash machines are, is
the developer's to choose.

- The game still runs everything around the screen: the walk-up, the camera, the player's hand
  and the way out. **The game's own cash machines put up no screen yet:** the game turns every
  player away there ("You need a bank account to use ATMs"), so a page set on their models is not
  seen. For a bank of your own, put the page at the machine yourself
  ([At one of the map's own props](#at-one-of-the-maps-own-props)). Once the game serves players
  there, `atms` must be **on** in `server.toml`: with it off the game never walks the player up.
- `models` is one model or a list of up to 8, by name or 64-bit key. A model is one DUI's at a
  time: another DUI of the same resource takes it over, another resource's raises. A game has
  at most 4 DUIs on models' screens.
- The page keeps its own size; the screen stretches it. A cash machine's screen was seen square,
  1024 by 1024, on a glass of about 4:3, so a page of 1024 by 768 or 1280 by 960 fits it.
- `options.index` picks one of a prop's screens by the game's number for it (any when not
  given).
- [`dui:GetModelScreen()`](ref:method/Dui:GetModelScreen) says, once a frame, whether such a
  screen is up now: the prop (`entity`), its `model`, its `position`, and `shown`. `shown`
  stays false when the game's own picture is still on the glass this time, for instance while
  another screen of the same size is up nearby (a phone out at the machine); the game's log says
  why.
- `nil`, `dui:Delete()` or the end of the run gives the screens back from the next time.
- The method answers false where this game cannot put pages on its models' screens: another game
  build, as the game's log says, or a game in a safe start, which draws no pages.

```lua
local CASH_MACHINES = { 'prop_am_atm_03a', 'prop_am_atm_05a' }

local BankScreen = InGameFunction(function()
    local glass = Dui.Create('ui/bank.html', { width = 1024, height = 768 })
    if not glass:SetOnModelScreen(CASH_MACHINES) then
        return
    end
    while true do
        local screen = glass:GetModelScreen()
        glass:Send({ open = screen ~= nil and screen.shown })
        Thread.Wait(250)
    end
end)

BankScreen:RunForAll()
```

The model names above are props of the game's cash machines as the docs' catalog lists them. They
show how the call is written; the page appears there once the game serves players at them.

### A screen the player uses

The screens of some props are up only while a player uses them: a cash machine's, for one, with
the game's own menu still running behind the page. With `use = true` the framework treats the
screen being up as a visit, whatever the prop is:

- The visit opens when the page is on the glass (`shown`) and the player stands within 5 metres,
  not when the game's own picture stayed there. It ends when the game takes the screen down, or when the player walks more than
  5 metres away for 3 seconds. `dui:GetModelScreen().used` is true meanwhile.
- The player's server hears it: [`Player.OnModelScreenOpened`](ref:hook/Player.OnModelScreenOpened)
  and `Player.OnModelScreenClosed`, and [`player:GetModelScreen()`](ref:method/Player:GetModelScreen)
  while it lasts. The server takes it only for a resource that runs and has `dui_pages`, for a
  place within 10 metres of the living player, and one screen a player at a time. It ends the
  visit by itself when the player dies, goes more than 15 metres away, reconnects or leaves, when
  the resource stops, and when their game says nothing of it for 15 seconds.
- That a player uses a screen is the word of their game, as are the model and the place: the
  server knows only that the place is near them. Decide everything of worth on the server, and
  where it matters that a machine stands there, compare `position` with a list of your own.
- While it lasts, a transfer between cash and bank that the player's game makes (a cash machine's
  hidden menu) is refused, for this player only: move money with
  `player:Deposit` and `player:Withdraw` from the page's `Nui.call` handlers on the server.
- `hold` names up to 16 of the game's actions (`'INPUT_...'` or their ids) that are the page's
  during the visit: the game does not act on them, and
  [`dui:WasActionPressed(action)`](ref:method/Dui:WasActionPressed) says when one went down. The
  first half second of a visit counts no press (the one that started it). Not while the game's
  menu or a page has the keyboard. Never hold the player's movement. Which actions a machine's
  menu answers to still needs finding in the game; the keyboard always comes through
  `Key.WasPressed`.

```lua
local Bank = InGameFunction(function(machines)
    local glass = Dui.Create('ui/bank.html', { width = 1024, height = 768 })
    glass:SetOnModelScreen(machines, { use = true })
    while true do
        local screen = glass:GetModelScreen()
        if screen ~= nil and screen.used then
            for _, key in ipairs({ 'UP', 'DOWN', 'RETURN' }) do
                if Key.WasPressed(key) then glass:Send({ key = key }) end
            end
        end
        Thread.Wait(0)
    end
end)

Bank:RunForAll({ 'prop_am_atm_03a', 'prop_am_atm_05a' })

Nui.OnCallback('deposit', function(player, data)
    if player:GetModelScreen() == nil then return { ok = false } end
    return { ok = player:Deposit(math.tointeger(tonumber(data.amount)) or 0) }
end)
```

The package's example resources include a whole bank page as `atm-screen`. It waits for the game's
cash machines too. A screen the player uses has not been checked in the game yet.

### Finding the models that carry a screen

Start the game with the developer switch `ROMEVI_SCREENS_TRACE=1` (in the launcher's developer
settings) and use the prop in the game. The game's log then names every screen the game makes,
puts on a prop (with the prop's model key and place) and lets go, and every texture of a screen
the game draws with. The model key in those lines is what `SetOnModelScreen` takes.

The page on a model's screen is new, works on Windows only (under Wine or Proton it is not
tried yet), and still needs checking in the game.

## The page side

A page drawn into the world has the same `Nui` object as the page over the screen
(`Nui.resource`, `Nui.call`, `Nui.onMessage`), and one more member:

| Member | What it is |
| --- | --- |
| [`Nui.dui`](ref:page/dui) | The number of the DUI the page is drawn into (`dui.Id` in the game); `null` in the page over the screen. |

Messages wait for the page, as they do for the page over the screen: what `dui:Send` sends
before the page listens reaches it once it does. `Nui.call` from a page in the world goes to the
resource's callbacks, as the page over the screen's calls do. It hears the mouse and the keyboard as
any page does while it has the [focus](#mouse-and-keyboard).

## Text over a place or a player

A sign or a fixed label is a page on a surface, as above. Text that must face the camera and
keep its size at any distance (a name over a player, a label over a door) is drawn by the
resource's page over the screen instead: an in-game function finds where each place is on the
screen every frame and sends the screen places to the page, which puts its labels there.

- `GRAPHICS.GET_SCREEN_COORD_FROM_WORLD_COORD(position, Native.Out('float'), Native.Out('float'))`
  gives whether the place is on the screen, then its `x` and `y`, each from 0 to 1.
- For an entity, `ENTITY.IS_ENTITY_ON_SCREEN(entity)` and `ENTITY.IS_ENTITY_OCCLUDED(entity)` say
  whether it is in view and whether something hides it, and `ENTITY.GET_ENTITY_COORDS(entity,
  true)` where it is. A `Player` given as the function's argument arrives as their ped.

```lua
Labels = InGameFunction(function(targets)
    -- How far above a player's feet the label goes, in metres; 0 ms waits one frame.
    local LABEL_HEIGHT, FRAME_MS = 1.1, 0
    while true do
        local shown = {}
        for name, ped in pairs(targets) do
            if ped and Native.Entity.IS_ENTITY_ON_SCREEN(ped)
                and not Native.Entity.IS_ENTITY_OCCLUDED(ped) then
                local at = Native.Entity.GET_ENTITY_COORDS(ped, true)
                local onScreen, x, y = Native.Graphics.GET_SCREEN_COORD_FROM_WORLD_COORD(
                    Vector3(at.x, at.y, at.z + LABEL_HEIGHT), Native.Out('float'), Native.Out('float'))
                if onScreen then shown[#shown + 1] = { text = name, x = x, y = y } end
            end
        end
        Nui.Send({ labels = shown })
        Thread.Wait(FRAME_MS)
    end
end)
```

The server runs it in a player's game with the players to label, by name
(`Labels:Run(viewer, { [other.Name] = other })`), and the page places each label at `x * 100` %
across and `y * 100` % down. Sending every frame is the most a page takes; a label that may lag
a little can be sent less often. These natives are not tried in the game yet.

## At one of the map's own props

A page can stand at one of the map's own props: a cash machine, a vending machine, a payphone,
a screen on a wall. Most of those are parts of the map, not objects a native can find, so an
in-game function asks for them by their model with
[`MapProp.FindNear(position, radius, models)`](ref:function/MapProp.FindNear):

```lua
local AtMachine = InGameFunction(function()
    local here = Native.Entity.GET_ENTITY_COORDS(Native.Player.PLAYER_PED_ID(), true)
    local machines = { 'prop_am_atm_fleeca_01a', 'prop_am_atm_generic_01a' }
    local machine = MapProp.FindNear(here, 30.0, machines)[1]
    if not machine then return end
    local page = Dui.Create('ui/atm.html', { width = 640, height = 480 })
    page:AddQuad('screen', {
        position = machine.position + Vector3(0.0, 0.0, 1.9),
        rotation = machine.rotation,
        width = 0.6, height = 0.45,
    })
    Thread.Wait(10000)
end)
```

- `models` is one model or a list of up to 16, by name (as the docs' catalog of objects names
  them) or by 64-bit key; `radius` is at most 50 metres. Up to 64 props come back, nearest first,
  each with its `model` (its key), `position` (its origin), `rotation` and `distance`.
- `rotation` is the prop's pitch, roll and heading, as `dui:AddQuad` takes it. It is nil when the
  game's transform of the prop did not read as a rotation: then place the page by hand.
- A function asks at most once a frame; a search every half second is plenty for a player who
  walks up to something.
- The map is the same in every player's game: a resource can also find its props once, keep their
  positions in a table, and use them on the server.
- Your resource shows its own prompt: read a key with [`Key.WasPressed`](ref:function/Key.WasPressed@ingame)
  when the player is close, or put an [`Interaction`](ref:class/Interaction) there.

What is still missing: the game's pad buttons are not read. Finding the map's props is new and still needs checking in the game: on a game build whose search is not
the one expected, only the game's objects are found, and the game's log says so once.

For a bank of your own at the game's cash machines, turn the game's own machines off with
`atms = false` under `[places]` in `server.toml`, so the game's menu does not open under your page. The package's
example resources include one as `atm-page`: it shows the player's balances above the nearest
machine, E and R deposit and withdraw $100, and H gives the player the mouse to click the page's
buttons, with
[`player:Deposit`](ref:method/Player:Deposit) and [`player:Withdraw`](ref:method/Player:Withdraw).

## How it is drawn

- The surface becomes part of the game's own picture of the world. **The game's HUD and menus lie
  over it**: the minimap, help boxes, money, the weapon wheel, the pause menu. The pages over the
  screen (HUDs, menus) do too.
- What stands nearer to the camera **hides** a surface, pixel by pixel: the player, other people,
  vehicles, walls and props.
- See-through things do not hide it: glass, smoke, rain and water in front of a sign look as if
  they were behind it.
- Put a sign on a wall at least 2 centimetres in front of it, and a little more for one that is
  seen from far away, so the wall does not hide parts of it.
- The page has its own light, like a screen that is on: its colors are the same by day and by
  night, and it does not light up what is around it. Make a page for a dark place dark itself.
- While the game blurs its picture behind the weapon wheel or the pause menu, the surface is not in
  that blurred picture.
- When the game's depth cannot be read, with an unknown game build or graphics setup, the surface
  is drawn over everything in the world instead. The game's log then has one line that starts with
  `pages in the world: they are drawn over the picture` and says why. For a moment without depth,
  as when the camera cuts to another place, the surface is not drawn.
- It is drawn from its front only, and up to 60 metres from the camera.
- When the game's own picture cannot be found, the surface is drawn over the finished picture
  instead, and then it also covers the game's HUD and menus. The log's line for that starts with
  `pages in the world: they are drawn over the finished picture`.

## Limits

| Limit | Value |
| --- | --- |
| DUIs one run of an in-game function has at once | 4 |
| DUIs in one game, all resources together | 8 |
| Their pixels together | two pictures of 1920 x 1080 |
| Surfaces of one DUI | 8 |
| DUIs on models' screens in one game | 4 |
| Models one DUI is claimed for | 8 |
| Pages a resource names in `dui_pages` | 32 |
| One message | 256 KiB |

`Dui.Create` raises when a limit is reached, outside a run, or for an option it does not know.
A page that is not one of the resource's `dui_pages` shows nothing, and the game's log says
why.
