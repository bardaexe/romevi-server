---
title: Voice
description: How far each player's voice carries, any number of named ranges, channels for radios and calls, and muting or turning players up or down, with the Voice group.
audience: developers
order: 25
section: The shared world
---

# Voice

When the server's owner turns voice on (`set voice_radius` in `server.cfg`), players hear the
players near them. Each player's game sends its speech to the server, and the server hands it on
at once to everyone who should hear it: the game never decides who hears whom. Your resources
decide how far each voice carries, and who hears whom from anywhere, with the
[`Voice`](ref:class/Voice) group.

- **Near.** A voice carries as far as the speaker's range, to players in the same
  [routing bucket](routing-buckets.md). The listener's game fades it out towards the edge of that
  range and places it left or right by where the speaker stands. The server sends where the
  speaker is with their voice, so one behind a wall, whom the listener's game is not sent
  ([Visibility](visibility.md)), is still heard from the right place.
- **Ranges.** Name as many ranges as you like, each a distance in metres, and give a player one.
  A player with no range carries the server's own `voice_radius`.
- **Channels.** Members of a channel hear each other anywhere in the world, whatever their bucket,
  at full volume: a radio, a phone call, a dispatch line. There is no limit on how many channels
  there are or how many a player is in.

While the server has no voice, every change answers `false, 'unsupported'` and nothing is kept.
[`Voice.IsEnabled()`](ref:function/Voice.IsEnabled) says which.

## Ranges

```lua
Voice.SetRange('whisper', 3)
Voice.SetRange('shout', 40)

Command.Register('voice', function(player, args)
    if not player then return end
    local range = args[1]
    if range == 'talk' then range = nil end
    local ok, why = Voice.SetPlayerRange(player, range)
    print(player.Name, ok and ('now ' .. (range or 'talks')) or why)
end, { params = { { name = 'range', type = 'string' } } })
```

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.SetRange(name, metres)`](ref:function/Voice.SetRange) | `boolean, reason?` | Makes a range, or changes how far it carries (1 to 1,000 metres). Everyone who has it carries the new distance at once. |
| [`Voice.RemoveRange(name)`](ref:function/Voice.RemoveRange) | `boolean` | Takes it away: its players carry the server's own radius again. |
| [`Voice.GetRange(name)`](ref:function/Voice.GetRange) | `number?` | Its metres. |
| [`Voice.GetRanges()`](ref:function/Voice.GetRanges) | `table` | Every range and its metres. |
| [`Voice.GetDefaultRange()`](ref:function/Voice.GetDefaultRange) | `number?` | The server's own `voice_radius`. |
| [`Voice.SetPlayerRange(player, name?)`](ref:function/Voice.SetPlayerRange) | `boolean, reason?` | Gives a player a range; none gives back the server's own. A name that is not a range is refused with [`'invalid'`](ref:reason/invalid). |
| [`Voice.GetPlayerRange(player)`](ref:function/Voice.GetPlayerRange) | `string?` | Their range's name. |

A range's or a channel's name is 1 to 64 letters, digits or signs, with no spaces.

## Channels

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.JoinChannel(player, channel, how?)`](ref:function/Voice.JoinChannel) | `boolean, reason?` | Puts a player in a channel: `'talk'` (the default), `'radio'` or `'listen'`. Joining again changes how. |
| [`Voice.LeaveChannel(player, channel)`](ref:function/Voice.LeaveChannel) | `boolean` | Takes them out. A channel goes when its last member leaves. |
| [`Voice.GetPlayerChannels(player)`](ref:function/Voice.GetPlayerChannels) | `table` | Each channel they are in, and how. |
| [`Voice.GetChannelPlayers(channel)`](ref:function/Voice.GetChannelPlayers) | `Player[]` | Its members. |
| [`Voice.SetTransmitting(player, on)`](ref:function/Voice.SetTransmitting) | `boolean, reason?` | Whether they are heard on their `'radio'` channels. |
| [`Voice.IsTransmitting(player)`](ref:function/Voice.IsTransmitting) | `boolean` | Whether they are. |

How a member is heard:

| How | Heard on the channel | Hears the channel |
| --- | --- | --- |
| `'talk'` | Whenever they speak | Yes |
| `'radio'` | Only while transmitting | Yes |
| `'listen'` | Never | Yes |

A player near the speaker who is also in the channel hears them once, near. Speaking on a channel
does not stop a voice carrying near: everyone around the speaker hears them as well.

```lua
-- A radio: members hear the channel; F5 transmits while it is held.
Player.OnSpawned(function(player)
    Voice.JoinChannel(player, 'city', 'radio')
end)

Key.OnPressed('F5', function(player)
    Voice.SetTransmitting(player, true)
end)

Key.OnReleased('F5', function(player)
    Voice.SetTransmitting(player, false)
end)
```

## Muting and volume

Players have no key or menu of their own to mute someone or turn them up or down: your resource
decides whether they can, and how. The server's functions change what one listener hears of one
speaker; the in-game functions change it in the player's own game only, for a menu or command
your resource offers there.

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.SetMuted(listener, speaker, muted)`](ref:function/Voice.SetMuted) | `boolean, reason?` | Whether `listener` hears `speaker` at all, near and on channels. The server stops sending that speech to that listener. |
| [`Voice.IsMuted(listener, speaker)`](ref:function/Voice.IsMuted) | `boolean` | Whether it is muted. |
| [`Voice.SetVolume(listener, speaker, percent)`](ref:function/Voice.SetVolume) | `boolean, reason?` | How loud `listener` hears `speaker`: 0 to 200 percent, 100 as they speak. |
| [`Voice.GetVolume(listener, speaker)`](ref:function/Voice.GetVolume) | `integer?` | That volume, 100 unless changed. |

```lua
-- /mute <id> and /unmute <id>: a player mutes another for themselves.
Command.Register('mute', function(player, args)
    local other = Player.Get(args[1])
    if player and other then Voice.SetMuted(player, other, true) end
end, { params = { { name = 'id', type = 'integer' } } })

Command.Register('unmute', function(player, args)
    local other = Player.Get(args[1])
    if player and other then Voice.SetMuted(player, other, false) end
end, { params = { { name = 'id', type = 'integer' } } })
```

In an [in-game function](in-game-functions.md), the same for the player whose game runs it. It
is kept in that game only, until the player leaves the server; the server does not know of it.

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.SetLocalMuted(speaker, muted)`](ref:function/Voice.SetLocalMuted@ingame) | `boolean, reason?` | Whether this game plays `speaker` (a player's id). |
| [`Voice.IsLocalMuted(speaker)`](ref:function/Voice.IsLocalMuted@ingame) | `boolean` | Whether it is muted here. |
| [`Voice.SetLocalVolume(speaker, percent)`](ref:function/Voice.SetLocalVolume@ingame) | `boolean, reason?` | How loud this game plays them: 0 to 200 percent. |
| [`Voice.GetLocalVolume(speaker)`](ref:function/Voice.GetLocalVolume@ingame) | `integer` | That volume, 100 unless changed. |

A server volume and an in-game volume multiply: 50 percent on the server and 50 percent in the
game play a speaker at a quarter. A speaker muted either way is not heard.

## What players hear and say

Players talk while they hold their talk key (N unless they chose another in the launcher), or,
if they turned on the open microphone in the launcher, whenever they speak; their game then
shows "OPEN MIC" in the bottom-left corner while it listens, and "MIC" while their speech goes
out. Nobody talks while the game is not in front, while its own menu is open or while one of
your [pages](pages.md) has the keyboard. Each player chooses their microphone, speakers,
microphone volume, voice volume and noise suppression in the launcher; your resource cannot
change those or the talk key.

## What lasts

Ranges and channels belong to the server, not to the resource that made them: they stay when it
stops, and any resource may change them. A player's range, transmitting, channels, mutes and volumes go when they leave the server. Nothing of it is saved across restarts: set your ranges when your resource
starts.

## Limits

- A speaker sends at most 30 frames of speech a second (a frame is 40 ms of sound); more are
  dropped.
- The server follows every player with a place in the world for voice (up to 2048, the most a
  server seats).
- A player with no place in the world yet (not spawned) neither speaks nor hears.
