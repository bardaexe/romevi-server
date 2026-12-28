---
title: Screenshots of players
description: Take a screenshot of a player's game with player:TakePhoto, of their own view or from a place; the player allows it in their launcher before they join.
audience: developers
order: 18
section: The shared world
---

# Screenshots of players

[`player:TakePhoto(width)`](ref:method/Player:TakePhoto) takes a screenshot of a player's game and gives
your server the PNG file, if the player allowed your server screenshots before they joined. Your manifest
names what for, and the player reads it:

```toml
# manifest.toml
permissions = { screenshots = "Staff look at your screen when you are reported" }
```

```lua
Command.Register('photo', function(_, args)
    local player = Player.Get(args[1])
    if not player then return 'No such player' end
    local ok, photo = pcall(function() return player:TakePhoto(320):Await() end)
    if not ok then return 'No photo: ' .. tostring(photo) end
    return ('%d by %d, %d bytes'):format(photo.width, photo.height, #photo.png)
end, { restricted = true, params = { { name = 'id', type = 'integer' } } })
```

## What the player decides, and when

Their launcher asks them once, before they join, together with everything else your server's resources
want ([Permissions](manifest.md#permissions)). They allow screenshots for your server, for this visit, or
not at all; a no keeps nobody out. **Nothing is asked while they play**, and nothing in the game shows a
screenshot being taken: the launcher's window says so, and it says later when your server last took one.

Their game takes a screenshot only while their launcher says they allow it, whatever your server sends.
They can take the answer back in the launcher at any time; it counts within two seconds, and a screenshot
not sent yet is dropped. The promise then rejects with one of these:

| Reason | What it means |
| --- | --- |
| `the player did not allow screenshots` | They said no, or took their yes back |
| `the player was not asked about screenshots before joining; they are asked at their next join` | Your resource started, or came to name `screenshots`, after they joined |
| `the player has no launcher to be asked about screenshots` | There is none (a bot), or it does not answer |
| `the player's game could not take the photo: this version of the game cannot take a photo from a place` | You asked for [a place](#a-screenshot-from-a-place) and their ROME VI is older than that. They update it |
| `the player's game could not take the photo: the player's game runs in a safe start, without ROME VI's drawing` | Their last starts failed, so this one leaves out what draws over the game. Once it reached the world, their next start is a normal one |

A resource whose manifest does not name `screenshots` gets an error at the call.

## The screenshot

- It is the frame as the game drew it, before any page or menu of your server's or of ROME VI's
  is drawn on it. A page [in the world](world-pages.md) is part of the game's picture, so it shows.
- `width` is the widest it is, 64 to 1280 pixels (640 when left out): a wider frame is scaled
  down to fit. A screenshot is at most 4 MiB.
- The promise resolves with a [`Photo`](ref:shape/Photo) (`width`, `height`, `png`). Beside the reasons
  above it rejects when the game draws in HDR (a screenshot cannot be taken of it yet) or did not send the
  screenshot within 30 seconds.
- The player's game takes one screenshot at a time, and writes each one it takes in its log.

## A screenshot from a place

Give `player:TakePhoto` a [`PhotoCamera`](ref:shape/PhotoCamera) as its second argument and the
screenshot is taken from that place instead of the player's own view:

```lua
Command.Register('overview', function(_, args)
    local player = Player.Get(args[1])
    if not player then return 'No such player' end
    local at = player:GetPosition()
    if not at then return player.Name .. ' is not in the world' end
    local camera = { from = at + Vector3(0, 0, 40), lookAt = at, fieldOfView = 60 }
    local ok, photo = pcall(function() return player:TakePhoto(640, camera):Await() end)
    if not ok then return 'No photo: ' .. tostring(photo) end
    return ('%d by %d, from above'):format(photo.width, photo.height)
end, { restricted = true, params = { { name = 'id', type = 'integer' } } })
```

- `from` is where the camera is, `lookAt` the place it looks at, and `fieldOfView` how wide it
  sees, 5 to 120 degrees (50 when left out).
- The player keeps seeing their own view. Their game holds the last frame of it on the screen for
  the moment the camera shows, with your pages, menus and the player's own overlay still live over
  it, takes the screenshot from the camera and goes back.
- It is a screenshot like any other: the same `screenshots` permission, the same answer of the
  player's, and their launcher tells it the same way.
- Beside the reasons above, the promise rejects with `the player is not spawned`, `the player is
  spectating`, `the camera is farther than 200 metres from the player` (their game has the world
  loaded only around them), when their game has no camera it can show, when they leave the world
  or start spectating before it is taken, while a resource holds their camera above the map
  ([`player.SkyCamera`](ref:class/PlayerSkyCamera)), and when it is not taken within a few seconds.

## Handle it with care

A screenshot shows what is on the player's screen. Take one only when your server needs it (a
report, a check), say why in the manifest and on your server's page, and don't keep it longer than
that. Your game mode must work for a player who allows nothing.

## See also

- [Recordings of players](recordings.md): `player:RecordVoice` and `player:RecordScreen`, asked
  and shown the same way.
- [Player profiles](player-profiles.md): what else a player may share with your server.
