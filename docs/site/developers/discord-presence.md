---
title: Discord presence
description: Change what players' Discord profiles show while they play on your server.
audience: developers
order: 20
section: Going further
---

# Discord presence

Players who run Discord see ROME VI on their profile, unless they turned off "Show what I'm
playing on Discord" in the launcher. On your server it shows, with no work from you: the
server's name, "Playing online" with the player count, how long they have played, and a
**View server** button to the server's page on the portal.

Server scripts can replace any part of it, for everyone or for one player.

## The functions

`player` is a player's id, or `-1` for everyone, now and later.

| Function | Sets |
| --- | --- |
| [`SetDiscordAppId(player, id)`](ref:function/SetDiscordAppId) | Your own Discord application: its name shows as "Playing ...", and images name its assets |
| [`SetDiscordRichPresenceDetails(player, text)`](ref:function/SetDiscordRichPresenceDetails) | The first line (default: the server's name) |
| [`SetRichPresence(player, text)`](ref:function/SetRichPresence) | The second line (default: "Playing online") |
| [`SetDiscordRichPresenceAsset(player, key)`](ref:function/SetDiscordRichPresenceAsset) | The large image: an asset key, or an `https://` image address |
| [`SetDiscordRichPresenceAssetText(player, text)`](ref:function/SetDiscordRichPresenceAssetText) | The large image's hover text |
| [`SetDiscordRichPresenceAssetSmall(player, key)`](ref:function/SetDiscordRichPresenceAssetSmall) | The small image |
| [`SetDiscordRichPresenceAssetSmallText(player, text)`](ref:function/SetDiscordRichPresenceAssetSmallText) | The small image's hover text |
| [`SetDiscordRichPresenceAction(player, index, label, url)`](ref:function/SetDiscordRichPresenceAction) | Button `0` or `1`. `nil, nil` removes it |
| [`ClearDiscordRichPresence(player)`](ref:function/ClearDiscordRichPresence) | Removes everything this resource set for `player` |

## An example

```lua
-- Everyone: the server's own line and a link to its Discord.
SetRichPresence(-1, 'Racing every night')
SetDiscordRichPresenceAction(-1, 0, 'Join our Discord', 'https://discord.gg/example')

-- One player: their job.
AddEventHandler('jobs:changed', function(player, job)
    SetRichPresence(player, 'On duty: ' .. job)
end)
```

## Rules

Checked when you call; a broken one raises an error naming it.

- Texts are 2 to 128 characters, without control characters.
- An application id is the 17 to 20 digits shown at discord.com/developers/applications. With
  your own application, upload its art there and set your own large image: ROME VI's logo is not
  one of its assets.
- Images are asset keys (letters, digits, `_`, `-`, `.`) or `https://` addresses, at most 256
  characters.
- Up to two buttons: a label of 1 to 32 characters and an `https://` address. Discord shows
  buttons to others, never to the player themselves.
- `nil` or `''` clears a field.

## Who wins

- A player's own values win over everyone's.
- Between resources, the one whose name comes later in alphabetical order wins a field both
  set.
- A player's values go when they leave, and a resource's when it stops.

The launcher reads the values every two seconds and sends a change to Discord at most once every
15 seconds (Discord's own limit), so a change can take that long to show.
