---
title: Text on the screen
description: Draw a resource's own text on each player's screen from an in-game function, in the game's own fonts, and keep it up to date.
audience: developers
order: 16
section: In players' games
---

# Text on the screen

A HUD line, a speedometer, a countdown or a hint does not need a page: an in-game function can
put text straight on the player's screen, in the game's own fonts, with
[`ScreenText`](ref:class/ScreenText). The game draws it every frame until the resource takes it
away.

```lua
local speedometer = InGameFunction(function()
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        local speed = Native.Entity.GET_ENTITY_SPEED(ped) * 3.6
        ScreenText.Set('speed', string.format('%d km/h', math.floor(speed)), {
            x = 0.95, y = 0.9, size = 40, font = 'condensed', align = 'right', outline = true,
        })
        Thread.Wait(100)
    end
end)

Player.OnSpawned(function(player)
    speedometer:Run(player)
end)
```

`ScreenText` is there only inside an in-game function: it is that player's screen.

## The functions

| Function | Returns | What it does |
| --- | --- | --- |
| [`ScreenText.Set(name, text, options?)`](ref:function/ScreenText.Set) | `true`, or `false, 'unsupported'` | Keeps a text under `name`; the same name again replaces it. |
| [`ScreenText.Remove(name)`](ref:function/ScreenText.Remove) | `boolean` | Takes the text off the screen; false when there was none. |
| [`ScreenText.RemoveAll()`](ref:function/ScreenText.RemoveAll) | `boolean` | Takes every text of the resource off; another resource's stay. |
| [`ScreenText.GetWidth(text, options?)`](ref:function/ScreenText.GetWidth) | `number?` | How wide the text would be, 0 to 1 of the screen; nil until the game's fonts are read. |

Texts show while the player is in the world. They are away while one of the game's own menus is
open (the pause menu with its map, a shop's menu) and while a loading screen is up. A text belongs to the resource, not to the run that set it: it stays after the function returns,
until it is removed, the resource stops, or the player leaves the server. Setting the same text
again every frame changes nothing, so a loop may simply set it each time.

## Options

The screen is taken as 1920 by 1080 pixels (16:9), whatever the player's own.

| Option | Default | What it is |
| --- | --- | --- |
| `x`, `y` | `0.5` | Where the text starts, 0 to 1 from the top left: the first line's top, and its start (its middle with `align = 'centre'`, its end with `'right'`). |
| `size` | `32` | The em in pixels of a 1080 high screen, 4 to 256. |
| `font` | `'regular'` | `regular`, `bold`, `condensed`, `heavy`, `mono`, `round`, `title` or `script`. |
| `colour` | white | `{ r, g, b }` or `{ r, g, b, a }`, each 0 to 255. |
| `align` | `'left'` | `'left'`, `'centre'` or `'right'`, for every line. |
| `wrap` | none | The width a line wraps at, between words, 0 to 1 of the screen. `\n` in the text always starts a new line. |
| `outline` | `false` | A dark edge around each letter. |
| `shadow` | `false` | A dark shadow below and right of each letter. |

The faces are the game's own: four art deco faces (`regular`, `bold`, `condensed`, `heavy`), a
monospaced one for numbers (`mono`: its digits and signs are its own, its letters `regular`'s), a
rounded one (`round`), the game's title face (`title`) and its script face (`script`). They hold
printable ASCII, the Latin-1 letters (umlauts and accents) and the usual dashes, quotes, the
ellipsis and the euro sign; anything else shows as `?`.

An option out of its bounds, an unknown option, a name of more than 64 bytes or a text of more
than 512 characters raises, naming what is wrong.

## Measuring

[`ScreenText.GetWidth`](ref:function/ScreenText.GetWidth) gives a text's longest line with the
same options, so one text can be placed after another, or a box drawn to fit:

```lua
local label = InGameFunction(function(place)
    local options = { x = 0.05, y = 0.1, size = 32 }
    ScreenText.Set('place', place, options)
    local width = ScreenText.GetWidth(place, options)
    if width then
        ScreenText.Set('tag', 'NEW', { x = 0.06 + width, y = 0.1, size = 32, colour = { 230, 40, 40 } })
    end
end)
```

## Limits

- A resource keeps at most 64 texts in a player's game; one more raises.
- Every letter is one of the game's script sprites, of which it draws some 400 a frame for every
  script together. So all texts of all resources draw at most 300 letters a frame. An outline
  draws each letter five times and a shadow twice: a 20-letter outlined line is 100.
- A text that does not fit in what is left of a frame is left out whole, never cut off half way;
  the texts are taken resource by resource and, in each, by name. The player's log says how many
  letters were left out. Keep texts short, and outlines for what must stand out.

## When it cannot show

The game's fonts are read from the game itself while it starts, and kept in memory only. That
works on the one game build ROME VI supports, and only when every function they are read with is
exactly as expected. Otherwise [`ScreenText.Set`](ref:function/ScreenText.Set) answers
`false, 'unsupported'`, keeps nothing, and the player's log says why. While the fonts are still
being read it answers `true`, and the text shows once they are.

Text drawn this way still needs checking in the game: report what you see.
