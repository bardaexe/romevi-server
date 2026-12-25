---
title: Player profiles
description: Ask for a player's ROME VI nickname, picture or email with player:GetProfile; every server gets the names, and the player decides the rest.
audience: developers
order: 18
section: The shared world
---

# Player profiles

Every ROME VI player has a profile on the portal: a picture, a username, a nickname, an email
address and a few words about themselves. Your server can ask for some of it with
[`player:GetProfile(fields)`](ref:method/Player:GetProfile). Every server gets the player's
picture, username and nickname; for everything else **the player decides** before they join, field by
field and server by server. The values always come from the portal, never from the player's PC.

## Asking

For `email` and `about`, your manifest names the field with the reason the player reads (see
[Permissions](manifest.md#permissions)); without it, asking for one is an error in the script:

```lua
permissions { email = 'We send your receipts there' }
```

`player:GetProfile` takes a list of fields, or one field as a string, and returns a
[`Promise`](ref:class/Promise) of a [`Profile`](ref:shape/Profile):

| Field of `Profile` | What it holds |
| --- | --- |
| `shared` | Each field the player shares, with its value: `{ nickname = 'Ana' }`. |
| `refused` | Every other field you asked for, as a list: `{ 'avatar' }`. |

The answer comes from the portal, which takes a moment, so the usual way is to wait for it in a
handler. Every handler runs as its own thread, so [`promise:Await()`](ref:method/Promise:Await)
works there:

```lua
Player.OnSpawned(function(player)
    local profile = player:GetProfile({ 'nickname', 'avatar' }):Await()
    for _, field in ipairs(profile.refused) do
        print(player.Name, 'did not share', field)
    end
end)
```

`profile.shared.nickname` is then the nickname, or nil when it was refused. The examples on this
page print which fields were shared, never their values (see
[Handle it with care](#handle-it-with-care)).

To go on without waiting, give [`promise:Then`](ref:method/Promise:Then) a function. It runs when
the answer arrives; it should not wait itself.

```lua
Player.OnSpawned(function(player)
    player:GetProfile('nickname'):Then(function(profile)
        local shared = profile.shared.nickname ~= nil
        print(player.Name, shared and 'shares a nickname' or 'keeps their nickname')
    end, function(reason)
        print('The portal did not answer:', reason)
    end)
end)
```

## The fields

| Field | What you get | Who decides |
| --- | --- | --- |
| `avatar` | An `https://` address of their picture on the portal, or `''` | Always shared |
| `username` | Their portal username (unique, lower case) | Always shared |
| `nickname` | The name they chose to be called, or `''`. A `~` in it is a `-`, so it cannot bring the game's marks into your texts | Always shared |
| `email` | Their email address, only while it is verified on the portal | The player |
| `about` | What they wrote about themselves | The player |
| `screenshots` | `''`: a permission, not a value. While it is shared, [`player:TakePhoto`](ref:method/Player:TakePhoto) may take photos of their game ([Photos of the player's game](#photos-of-the-players-game)) | The player |

- **Always shared** fields are never refused for a player with a ROME VI account: the player is
  not asked, and the username and nickname are answered at once, from what the portal proved
  when the player joined.
- A field the player shares but left empty is `''` (no picture, nothing about themselves).
- A name that is not one of these fields is an error in your script.

## When the promise rejects

The promise **rejects only when the portal cannot be reached**: the network, or an outage. The
reason is the server's text, `the portal is unreachable: ...`. Then `promise:Await()` raises it in
the waiting handler, and `pcall` catches it as any error; `promise:Then`'s second function gets it.
A rejection that nothing handles is logged as an error of your resource.

Everything else is an answer, never a rejection: a field the player refused, or was not asked about,
is in `refused`.

## What the player sees

Before they join, their launcher shows one window with everything your server's resources want. For
`email` and `about` it names the field and shows your reason as your server's own words. The email
address carries a warning: with it, your server's owner can reach the player outside the game. Nothing is
allowed unless the player chooses it, and a no keeps nobody out. Your server's name comes from the portal,
so a server cannot pose as another.

Nothing is asked while they play. A decision is kept per player, per server, per field. The player can
change it at any time in their launcher or on the portal. Turning a field off stops future answers; what
your server already got cannot be taken back.

## When everything is refused at once

The promise resolves at once with every field you asked for refused (or with the decisions
already made) when:

- the server runs without a license, so it has no portal to ask;
- the player has no ROME VI account on this server (a sign-in without the portal);
- the portal does not see the player on your server. The portal knows where a player is from the
  server they joined in the launcher's server list. A server players join "On this PC", without
  its portal listing, gets no profile;
- the portal refuses the request.

## Photos of the player's game

[`player:TakePhoto(width)`](ref:method/Player:TakePhoto) takes a photo of the player's game and
gives your server the PNG file, only while the player shares `screenshots` with your server. It
asks the player's decision first, every time, as `player:GetProfile('screenshots')` does: a
player who has not decided yet is asked, a player who refused (or has no ROME VI account) gets no
photo taken, and a player who turns it off on the portal is never photographed again.

```lua
Command.Register('photo', function(_, args)
    local player = Player.Get(args[1])
    if not player then return 'No such player' end
    local ok, photo = pcall(function() return player:TakePhoto(320):Await() end)
    if not ok then return 'No photo: ' .. tostring(photo) end
    return ('%d by %d, %d bytes'):format(photo.width, photo.height, #photo.png)
end, { restricted = true, params = { { name = 'id', type = 'integer' } } })
```

- The photo is the frame as the game drew it, before any page or menu of your server's or of
  ROME VI's is drawn on it.
- `width` is the widest the photo is, 64 to 1280 pixels (640 when left out): a wider frame is
  scaled down to fit. A photo is at most 4 MiB.
- The promise resolves with a [`Photo`](ref:shape/Photo) (`width`, `height`, `png`) and rejects
  with why not: the player does not share screenshots, the portal could not be reached, the game
  draws in HDR (a photo cannot be taken of it yet), or the game did not send the photo within
  30 seconds.
- The player's game takes one photo at a time, and writes each one it takes in its log.

## Handle it with care

A profile is personal data, and the player trusts your server with it.

- **Ask only for what your server uses**, when it uses it, and say why on your server's page.
- **The player can refuse** any field, now or later. Your game mode must work without it: a
  player who shares nothing still plays.
- **Don't store the email address** unless your server truly needs to reach the player, and keep
  what you store to what you need. Delete it when it is no longer needed.
- **Don't print profile values** to the console or your logs. ROME VI never logs them either.
- **A photo shows what is on the player's screen.** Take one only when your server needs it
  (a report, a check), and don't keep it longer than that.

## See also

- [Players](players.md): joining, spawning and everything else about a player.
- [Threads and timers](threads-and-timers.md): promises, waiting and `Then`.
- [Pages](pages.md): showing a picture or a name in a page drawn over the game.
