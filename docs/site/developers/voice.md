---
title: Voice
description: How far each player's voice carries, any number of named ranges, channels for radios and calls, muting or turning players up or down, and effects such as a radio's sound or a muffled voice, with the Voice group.
audience: developers
order: 25
section: The shared world
---

# Voice

When the server's owner turns voice on (`radius` under `[voice]` in `server.toml`), players hear the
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
- **Effects.** A voice sounds as it is spoken, unless you give a channel or a player an effect: a
  radio's thin sound, a muffled voice, an echo.

While the server has no voice, every change answers `false, 'unsupported'` and nothing is kept.
[`Voice.IsEnabled()`](ref:function/Voice.IsEnabled) says which.

While a player talks, their mouth moves: each game plays the game's own talking clip on the face of every
player whose voice it plays, and on its own player's while their voice goes out. Nothing more is sent for
it, so nobody sees a mouth move whose voice they do not hear.

- The clip is short and starts again while the player talks: a mouth may move for up to a second and a
  half after they stopped.
- A player who holds the talk key without speaking moves no mouth. Loud noise from their microphone does.
- The dead do not talk, and a face your resource animates with `PLAY_FACIAL_ANIM` is left alone for ten
  seconds.
- While your resource [records a player's game](recordings.md#recording-the-game), that game moves only the
  mouths of those whose voice is in the recording.
- The owner turns it off with [`voice.talking_faces = false`](ref:setting/talking_faces); a resource turns
  it off for one player's game, or a bucket's, as any [game system](game-systems.md)
  (`player:SetGameSystem('talking_faces', false)`).

Not checked in the game yet.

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

## A volume per channel

A listener can also hear a whole channel louder or quieter: a radio volume knob, a quiet
dispatch line.

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.SetChannelVolume(listener, channel, percent)`](ref:function/Voice.SetChannelVolume) | `boolean, reason?` | How loud `listener` hears `channel`: 0 to 200 percent, 100 as it comes. Kept until changed or they leave, also while they are out of the channel. |
| [`Voice.GetChannelVolume(listener, channel)`](ref:function/Voice.GetChannelVolume) | `integer` | That volume, 100 unless changed. |
| [`Voice.GetChannelVolumes(listener)`](ref:function/Voice.GetChannelVolumes) | `table<string, integer>` | Every channel volume set for them, by channel. |

A voice heard on a channel plays at the listener's volume for that speaker times the channel's
volume, over 100, at most 200: a speaker at 50 percent on a channel at 30 percent plays at 15.
When the speaker reaches the listener on several channels, the loudest counts. A listener near
the speaker hears them as near, at the speaker's volume alone, whatever the channel.

A radio knob each player keeps, saved with the player so it comes back when they join again:

```lua
Command.Register('radiovolume', function(player, args)
    local percent = args[1]
    if not player or not percent or percent < 0 or percent > 200 then return end
    if Voice.SetChannelVolume(player, 'police', percent) then
        player:SetData('radioVolume', percent, { persist = true })
    end
end, { params = { { name = 'percent', type = 'integer' } } })

Player.OnSpawned(function(player)
    local percent = player:GetData('radioVolume')
    if percent then Voice.SetChannelVolume(player, 'police', percent) end
end)
```

## Effects

Every voice sounds as it is spoken until a resource says otherwise. An **effect** changes how a
voice sounds on its way to a listener: thin and pressed as on a radio, dull as through a wall, with
the echo of a hall. You make as many as you need (up to 64), each a name and a few numbers, and give
them to channels and players. There are none to begin with, and nothing is changed for a player
unless a resource on your server gave them an effect.

```lua
Voice.SetEffect('radio', { highpass = 350, lowpass = 3000, drive = 35, noise = 8, squelch = 60 })
Voice.SetChannelEffect('police', 'radio')  -- everyone on the channel sounds like a radio
```

An effect changes how a voice sounds, never who hears it. The listener's game does the work, and a
changed game could leave it out: what must stay private is [muted](#muting-and-volume), or kept off
the channel.

### What an effect is made of

A number you leave out leaves the voice alone. Setting an effect again replaces all of its numbers,
and everyone who hears through it hears the change at once.

| Key | Values | Left out | What it does |
| --- | --- | --- | --- |
| `highpass` | 20 to 8,000 Hz, or 0 | 0 (off) | Cuts everything below: the thin sound of a small speaker. Must be below `lowpass` when both are set |
| `lowpass` | 100 to 20,000 Hz, or 0 | 0 (off) | Cuts everything above: a wall, a closed car, a mask |
| `drive` | 0 to 100 | 0 | Presses and distorts the voice, as a radio or a megaphone does |
| `noise` | 0 to 100 | 0 | Static under the voice while it speaks |
| `squelch` | 0 to 100 | 0 | A click when the voice starts, and a short burst of static when it stops |
| `reverb` | 0 to 100 | 0 | How much of a room's echo is mixed in |
| `room` | 0 to 100 | 50 | How long that room rings, about 0.3 to 2.5 seconds. Only with `reverb` |
| `fade` | 0.25 to 4 | 1 | How a voice heard near fades over its range: 1 evenly, below 1 it stays loud longer and drops near the end, above 1 it drops early. Not on channels |
| `volume` | 0 to 200 percent | 100 | The effect's own loudness |

Numbers to start from; change them until they sound right to you:

```lua
Voice.SetEffect('radio',     { highpass = 350, lowpass = 3000, drive = 35, noise = 8, squelch = 60 })
Voice.SetEffect('phone',     { highpass = 300, lowpass = 3400, drive = 10 })
Voice.SetEffect('muffled',   { lowpass = 700, volume = 80 })
Voice.SetEffect('megaphone', { highpass = 500, lowpass = 4000, drive = 55, fade = 0.5, volume = 130 })
Voice.SetEffect('hall',      { reverb = 45, room = 70 })
```

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.SetEffect(name, options)`](ref:function/Voice.SetEffect) | `boolean, reason?` | Makes an effect, or replaces its numbers. A wrong key or number is an error. |
| [`Voice.RemoveEffect(name)`](ref:function/Voice.RemoveEffect) | `boolean` | Takes it away: its voices play as they are at once. Whatever had it plays through it again if you make an effect of that name again. |
| [`Voice.GetEffect(name)`](ref:function/Voice.GetEffect) | `table?` | Its nine numbers. |
| [`Voice.GetEffects()`](ref:function/Voice.GetEffects) | `table` | Every effect, by name. |

### Where an effect applies

| Given to | What plays through it | For example | Set with |
| --- | --- | --- | --- |
| A channel | Every voice heard on that channel | A radio, a phone call | [`Voice.SetChannelEffect(channel, effect?)`](ref:function/Voice.SetChannelEffect) |
| A speaker | Their voice, for everyone near them | A megaphone, a mask | [`Voice.SetPlayerEffect(player, effect?)`](ref:function/Voice.SetPlayerEffect) |
| A listener | Every voice they hear near; with `'all'`, on channels too | A closed car, under water, knocked out | [`Voice.SetListenerEffect(listener, effect?, scope?)`](ref:function/Voice.SetListenerEffect) |
| A pair | How one listener hears one speaker near: an effect, or `false` for the voice as it is | Two players in the same closed car | [`Voice.SetPairEffect(listener, speaker, effect)`](ref:function/Voice.SetPairEffect) |

Leaving the effect out, or nil, clears it. Each answers `true`, or `false` and why: an effect that
does not exist is refused with [`'invalid'`](ref:reason/invalid). What is set is read with
[`Voice.GetChannelEffect(channel)`](ref:function/Voice.GetChannelEffect), [`Voice.GetPlayerEffect(player)`](ref:function/Voice.GetPlayerEffect),
[`Voice.GetListenerEffect(listener)`](ref:function/Voice.GetListenerEffect) (the effect and the scope) and
[`Voice.GetPairEffect(listener, speaker)`](ref:function/Voice.GetPairEffect).

One effect plays for each voice, the first that is set:

| Heard | First | Then | Then |
| --- | --- | --- | --- |
| Near | The pair's | The listener's | The speaker's |
| On a channel | The listener's, when set with `'all'` | The channel's | |

Effects do not add up: for a muffled radio, make one more effect. Someone near the speaker who is
also on the channel hears them near, so without the radio's sound. When two players share several
channels, the one the listener hears loudest counts (the first by name when they are as loud).
[`Voice.GetHeardEffect(listener, speaker, channel?)`](ref:function/Voice.GetHeardEffect) tells you which effect plays
near, or on a channel.

A closed car: voices are dull from the outside in and from the inside out, clear among the people in
it, and the radio stays clear:

```lua
Voice.SetEffect('muffled', { lowpass = 700, volume = 80 })

local cars = {}  -- each player in a car, and the car

local function leave(player)
    local car = cars[player]
    if not car then return end
    cars[player] = nil
    Voice.SetPlayerEffect(player, nil)
    Voice.SetListenerEffect(player, nil)
    for other, otherCar in pairs(cars) do
        if otherCar == car then
            Voice.SetPairEffect(player, other, nil)
            Voice.SetPairEffect(other, player, nil)
        end
    end
end

local function enter(player, car)
    Voice.SetPlayerEffect(player, 'muffled')
    Voice.SetListenerEffect(player, 'muffled')
    for other, otherCar in pairs(cars) do
        if otherCar == car then
            Voice.SetPairEffect(player, other, false)
            Voice.SetPairEffect(other, player, false)
        end
    end
    cars[player] = car
end

Vehicle.OnEntered(function(vehicle, player)
    leave(player)
    enter(player, vehicle)
end)

Vehicle.OnLeft(function(_, player) leave(player) end)
Player.OnLeft(leave)
```

## Who is talking

The server knows who talks: a player is talking while their voice reaches the server, and stops
300 ms after their last word, so the pauses between words do not count.

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.IsTalking(player)`](ref:function/Voice.IsTalking) | `boolean` | Whether they are talking now. |
| [`Voice.GetTalking()`](ref:function/Voice.GetTalking) | `Player[]` | Everyone talking now, by id. |
| [`Voice.GetHeardChannels(player)`](ref:function/Voice.GetHeardChannels) | `string[]` | The channels their voice goes to when they talk: those they are in to `talk`, and those they are on the `radio` of while transmitting. Near them they are always heard too. |
| [`Voice.OnTalkingChanged(fn)`](ref:hook/Voice.OnTalkingChanged) | `Handler` | `fn(player, talking)`: they started, or stopped. |

Talking is what the server hands on: a player without a place in the world yet is not talking,
and a player muted for everyone still is (they speak, nobody hears them). The game's own "MIC"
for the local player stays as it is; an indicator for everyone else is yours to draw, on a
[page](pages.md).

### In the player's game

An [in-game function](in-game-functions.md) reads who talks in that player's own game: only the
voices it plays.

| Function | Returns | What it does |
| --- | --- | --- |
| [`Voice.IsLocalTalking(player?)`](ref:function/Voice.IsLocalTalking@ingame) | `boolean` | With a player's id: their voice plays in this game now. Without one: the local player's own voice goes out now, as the "MIC" sign shows. |
| [`Voice.GetLocalTalking()`](ref:function/Voice.GetLocalTalking@ingame) | `integer[]` | The ids of the other players whose voice plays here now, in ascending order. |

A player muted in this game, muted for this player by the server, out of earshot, or anyone while
the player turned their voice volume down to nothing, is not talking here: nothing of theirs is
played. A player stays talking 400 ms after the last of their voice played, so the pauses between
words do not count. Without voice in the game both answer false and an empty list.

A talking list belongs here, not on the server: each player's page shows only the voices that
player hears, so nobody learns of speech they cannot hear, and nothing is sent over the network:

```lua
local talkingList = InGameFunction(function()
    while true do
        Nui.Send({ talking = Voice.GetLocalTalking(), me = Voice.IsLocalTalking() })
        Thread.Wait(250)
    end
end)

Player.OnSpawned(function(player)
    talkingList:Run(player)
end)
```

The page gets players' ids; names come from your own resource, which knows its players. Not
checked in the game yet.

### A radio light

On the server, a radio light for the speaker's own page while their voice goes out on a radio:

```lua
Voice.OnTalkingChanged(function(player, talking)
    local onRadio = false
    if talking then
        local how = Voice.GetPlayerChannels(player)
        for _, channel in ipairs(Voice.GetHeardChannels(player)) do
            if how[channel] == 'radio' then onRadio = true end
        end
    end
    Nui.Send(player, { radio = onRadio })
end)
```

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
stops, and any resource may change them. So do effects, and the effect of a channel, also while the
channel is empty. A player's range, transmitting, channels, mutes, volumes, channel volumes and
effects go when they leave the server. Nothing of it is saved across restarts: set your ranges and
effects when your resource starts.

## Recording a player

A resource can record a player's microphone into a file, if the player allows it before they join:
see [Recordings of players](recordings.md).

## Playing a recording

[`VoicePlayback.Play(name, options)`](ref:function/VoicePlayback.Play) plays one of your
resource's voice recordings through voice, in real time:

- `players`: these players hear it wherever they are in the world, as on a channel;
- or `position` (with `range`, 1 to 100 metres, 25 unless set, and `bucket`): everyone near
  hears it from there, faded with distance, as a player standing there would be;
- `effect` (a voice effect's name), `volume` (0 to 200 percent) and `from` (seconds in);
- `recordable = true`: a recording of a listener's game ([`player:RecordScreen`](recordings.md#recording-the-game))
  holds it too. Without it, it is left out there. Say so only for a recording whose speaker your server
  may still record.

```lua
Command.Register('listen', function(player, args)
    local playback = VoicePlayback.Play(args[1], { players = { player }, effect = 'radio' })
    return 'Playing ' .. playback.Name
end, { params = { { name = 'name', type = 'string' } } })
```

It plays as a speaker no player is: a player's mute or volume of another player never reaches it.
A listener hears at most 4 playbacks at once, and the server plays at most 16.
[`playback:Stop()`](ref:method/VoicePlayback:Stop) ends one, and
[`VoicePlayback.OnEnded`](ref:hook/VoicePlayback.OnEnded) says how each ended (`finished`,
`stopped`, `missing`).

**Listeners cannot tell a recording from live speech.** Their game shows no sign of it. Say in your
resource that it is one (a line of chat, a phone's voicemail screen, a tone before it), and never play
a recording as if the player were speaking now.

## Limits

- A speaker sends at most 30 frames of speech a second (a frame is 40 ms of sound); more are
  dropped.
- The server follows every player with a place in the world for voice (up to 2048, the most a
  server seats).
- A player with no place in the world yet (not spawned) neither speaks nor hears.
- A server has at most 64 effects, and at most 1,024 channels with one.
- The end of an effect (the burst of static, the echo ringing out) plays once a voice has been quiet
  for a moment: about a sixth of a second for the burst.
