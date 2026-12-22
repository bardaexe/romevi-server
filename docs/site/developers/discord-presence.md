---
title: Discord presence
description: Change what players' Discord profiles show while they play on your server.
audience: developers
order: 30
section: Going further
---

# Discord presence

Players who run Discord see ROME VI on their profile, unless they turned off "Show what I'm
playing on Discord" in the launcher. On a server from the server list it shows, with no work from
you: the server's name, its player count, how long they have played there, the server's logo as
the small image, and a **Join** button that brings a friend to the server.

A server that is not in the server list, such as one you test on your own PC, shows only "Playing
online" and what your resources set. Nothing of a server shows, its resources' part included, for
a player who turned off "Show the server on Discord and let friends join".

A resource can replace any part of it, for everyone or for one player, with the
[`Discord`](ref:class/Discord) group.

## The functions

| Function | Returns | What it does |
| --- | --- | --- |
| [`Discord.SetPresence(player, presence)`](ref:function/Discord.SetPresence) | `boolean` | This resource's presence for one player (a `Player` or their id). The table replaces what the resource set for them before. False when the player is not here. |
| [`Discord.SetDefaultPresence(presence)`](ref:function/Discord.SetDefaultPresence) | | This resource's presence for everyone, now and later. A player's own fields win over it. |
| [`Discord.ClearPresence(player)`](ref:function/Discord.ClearPresence) | `boolean` | Removes what this resource set for one player. False when the player is not here. |
| [`Discord.ClearDefaultPresence()`](ref:function/Discord.ClearDefaultPresence) | | Removes what this resource set for everyone. |

## The presence

A presence is one table, a [`DiscordPresence`](ref:shape/DiscordPresence). Every field is
optional:

| Field | What it is |
| --- | --- |
| `appId` | Your own Discord application's id, 17 to 20 digits: its name shows as "Playing ...", and the images name its assets. |
| `details` | The first line, 2 to 128 characters. |
| `state` | The second line, 2 to 128 characters. |
| `largeImage` | The large image: an asset name of the application (letters, digits, `_`, `-`, `.`) or an `https://` address, up to 256 characters. |
| `largeText` | The large image's hover text, 2 to 128 characters. |
| `smallImage` | The small image, as `largeImage`. |
| `smallText` | The small image's hover text, 2 to 128 characters. |
| `buttons` | Up to two buttons, each a [`DiscordButton`](ref:shape/DiscordButton). |

A button is `{ label = ..., url = ... }`: a label of 1 to 32 characters and an `https://` address
of up to 512 characters. Discord shows buttons to others, never to the player themselves.

Discord takes no buttons beside **Join**, so yours show only where there is no **Join**: with your
own `appId`, or while the server is full. Without buttons of yours, **View server** takes their
place, to the server's page on the portal.

## Examples

A line and a button for everyone, set when the resource starts:

```lua
Discord.SetDefaultPresence({
    state = 'Racing every night',
    buttons = { { label = 'Our website', url = 'https://example.com/' } },
})
```

One player's own line, and taking it away again:

```lua
Command.Register('duty', function(player)
    if not player then return end
    Discord.SetPresence(player, { state = 'On duty' })
end)

Command.Register('offduty', function(player)
    if not player then return end
    Discord.ClearPresence(player)
end)
```

## Rules

Checked when you call. A mistake is an error in the script:

- A value that breaks one of the limits above is an error that names the field.
- A key the presence does not have is an error that names the closest one (for `appid`, it
  names `appId`).
- Texts have no control characters.
- A field left out, or `''`, is not set: what is under it shows instead (the resource's default,
  another resource's, or ROME VI's own).
- An application id is the 17 to 20 digits shown on Discord's page for developers. With your own
  application, upload its art there and set your own large image: ROME VI's logo is not one of
  its assets. There is no **Join** button then: a join reaches the launcher only through ROME VI's
  application.

## Who wins

For each player, the server shows everyone's presence first and the player's own over it, field
by field:

- A player's own fields win over everyone's.
- Between resources, the one whose name comes later in alphabetical order wins a field both set.
- A field nobody sets shows ROME VI's own.
- What a resource set goes when it stops, and a player's when they leave.

The launcher updates Discord at most once every 15 seconds (Discord's own limit), the latest
presence winning, so a change can take that long to show, and setting one often costs nothing.
