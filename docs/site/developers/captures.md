---
title: Screenshots of players
description: Take a screenshot of a player's game with player:TakePhoto; the player allows it on their own PC, and sees each one taken.
audience: developers
order: 18
section: The shared world
---

# Screenshots of players

[`player:TakePhoto(width, reason)`](ref:method/Player:TakePhoto) takes a screenshot of a player's
game and gives your server the PNG file. The player decides whether your server may: their own
game asks them, their launcher keeps the answer on their PC, and their game refuses a screenshot
they did not allow, whatever your server sends. Your server never learns the answer itself, only
whether the screenshot came.

```lua
Command.Register('photo', function(_, args)
    local player = Player.Get(args[1])
    if not player then return 'No such player' end
    local ok, photo = pcall(function()
        return player:TakePhoto(320, 'A staff member checks a report about you'):Await()
    end)
    if not ok then return 'No photo: ' .. tostring(photo) end
    return ('%d by %d, %d bytes'):format(photo.width, photo.height, #photo.png)
end, { restricted = true, params = { { name = 'id', type = 'integer' } } })
```

## What the player is asked

The first time your server asks, the player's game shows a prompt of its own over everything:
your server's name as their launcher lists it, the name of the resource that asks, and the
`reason` you gave (at most 120 characters), marked as your server's own words. They answer with
the mouse:

| Answer | What it means |
| --- | --- |
| **Allow for this server** | This screenshot and later ones are taken without asking, until the player takes it back |
| **Only this time** | This one screenshot; the next one asks again |
| **Don't allow** | Refused, and kept as refused; your server may ask again once in a later play session |
| **Don't ask again for this server** (with Don't allow) | Refused at once from now on, until the player forgets it in their launcher |

Closing the prompt, pressing Esc or not answering within a minute is **Don't allow** for this play
session, and is not kept. A refused kind is not asked about again in the same play session: asking
again is refused at once.

Only the player's click answers the prompt: your server and your pages cannot answer it, and the
buttons take no click in the first moment after it shows, so a click meant for something else is
not an answer. The player can take an answer back at any time in the launcher's **Settings ›
General › Privacy**; their game hears it within a couple of seconds.

## What the player sees when one is taken

Each screenshot taken shows a notice in the top-left corner of the player's game for a few
seconds: your server's name and that it took a screenshot. The screenshot is sent to your server
only once that notice was drawn; a game that cannot show it (minimised, or during a loading
screen) sends nothing, and the promise rejects.

## The screenshot

- It is the frame as the game drew it, before any page or menu of your server's or of ROME VI's
  is drawn on it: the notice is not in it.
- `width` is the widest it is, 64 to 1280 pixels (640 when left out): a wider frame is scaled
  down to fit. A screenshot is at most 4 MiB.
- The promise resolves with a [`Photo`](ref:shape/Photo) (`width`, `height`, `png`) and rejects
  with why not: `the player did not allow screenshots`, `the player's launcher keeps no answers
  about screenshots` (a launcher too old to keep them: nothing is allowed then), the game draws
  in HDR (a screenshot cannot be taken of it yet), the notice could not be shown, or the game did
  not send it within 90 seconds (the player's minute to answer included).
- The player's game takes one screenshot at a time, and writes each one it takes in its log.

## Handle it with care

A screenshot shows what is on the player's screen. Take one only when your server needs it (a
report, a check), say why in `reason` and on your server's page, and don't keep it longer than
that. Your game mode must work for a player who allows nothing.

## See also

- [Recordings of players](recordings.md): `player:RecordVoice` and `player:RecordScreen`, asked
  and shown the same way.
- [Player profiles](player-profiles.md): what else a player may share with your server.
