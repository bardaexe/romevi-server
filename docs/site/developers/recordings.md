---
title: Recordings of players
description: Record a player's microphone with player:RecordVoice or their screen with player:RecordScreen; the player allows it in their own game, sees it while it records, and can stop it.
audience: developers
order: 18
section: The shared world
---

# Recordings of players

[`player:RecordVoice(options)`](ref:method/Player:RecordVoice) records a player's microphone into
a file of your resource's on the server, for as long as your script, the player and the server's
limits allow. The player decides whether your server may: their own game asks them, their
launcher keeps the answer on their PC, and their game refuses a recording they did not allow,
whatever your server sends. While it records, a **REC MIC** sign shows over their game.
[`player:RecordScreen(options)`](ref:method/Player:RecordScreen) records the player's screen the
same way, under a **REC SCREEN** sign ([below](#recording-the-screen)).

```lua
Command.Register('voicemail', function(player)
    local ok, recording = pcall(function()
        return player:RecordVoice({ reason = 'A voicemail for your friend' }):Await()
    end)
    if not ok then return 'No voicemail: ' .. tostring(recording) end
    Thread.Wait(10000)
    local file = recording:Stop():Await()
    return ('Saved %s: %.0f seconds'):format(file.name, file.seconds)
end)
```

## What the player is asked

The first time your server asks, the player's game shows the same prompt as for
[screenshots](captures.md#what-the-player-is-asked): your server's name, the resource that asks,
your `reason` (at most 120 characters) marked as your server's own words, and **Allow for this
server**, **Only this time**, **Don't allow** and **Don't ask again for this server**. Only the
player's click answers it. **Only this time** allows this one recording.

## What the player sees and can do

- **REC MIC** shows in the top-left corner of their game for as long as it records, with the key
  that stops it: holding **F10** for a second ends every recording at once. No page of yours can
  cover it. A frame of their microphone is kept only while that sign is drawn.
- Their microphone opens for the recording without the talk key. Nothing of it goes to other
  players: what they hear is still only what the player says with the talk key or the open
  microphone.
- Taking their answer back in the launcher ends a recording within a couple of seconds.
- A player who turned voice off, or plays on a server without voice, is not recorded.

## What your script gets

The promise resolves with a [`Recording`](ref:class/Recording) once the player's game started it,
and rejects with why not: `the player did not allow recording their microphone` (or `screen`),
`the player's voice is off` (a voice recording), `the player's launcher keeps no answers about recordings`, a name that is taken or
not a name, recordings off or full on this server, as many under way as the server allows, the
player being recorded already, or their game not answering in 90 seconds.

- `recording.Name` is its file's name (`voice-1-1767225600.ogg` when you give no `name`),
  `recording.Active` whether it still records, and
  [`recording:GetSeconds()`](ref:method/Recording:GetSeconds) and
  [`recording:GetBytes()`](ref:method/Recording:GetBytes) how much it kept.
- [`recording:Stop()`](ref:method/Recording:Stop) ends it and resolves with its
  [`RecordingFile`](ref:shape/RecordingFile) (`name`, `kind`, `bytes`, `seconds`) once the rest
  came.
- [`Recording.OnEnded`](ref:hook/Recording.OnEnded) says how each one ended:

| Reason | What happened |
| --- | --- |
| `stopped` | Your script stopped it, or your resource stopped |
| `player` | The player held the stop key |
| `revoked` | The player took their answer back in the launcher |
| `hidden` | The sign could not be shown for ten seconds (the game was minimised) |
| `slow` | The player's game could not send it as fast as it recorded |
| `left` | The player left the server |
| `full` | The server's room for recordings is full |
| `failed` | Something else went wrong (their microphone stopped, they turned voice off) |

## Recording the screen

`player:RecordScreen(options)` records the game's picture as the player sees it, without any page
of your server's or the framework's (as a [screenshot](captures.md) is), into an MP4 file. It is
asked, shown and ended exactly as a voice recording is, as its own kind: the player answers for
their screen apart from their microphone, and may allow both at once (the sign then says **REC MIC
+ SCREEN**). It has no sound.

```lua
Command.Register('replay', function(player)
    local ok, recording = pcall(function()
        return player:RecordScreen({ reason = 'A replay of your race', fps = 30 }):Await()
    end)
    if not ok then return 'No replay: ' .. tostring(recording) end
    Thread.Wait(60000)
    local file = recording:Stop():Await()
    return ('Saved %s: %.0f seconds, %d bytes'):format(file.name, file.seconds, file.bytes)
end)
```

| Option | Default | What it is |
| --- | --- | --- |
| `name` | `screen-<player id>-<unix seconds>` | The file's name, without `.mp4` |
| `reason` | none | Shown on the player's prompt, at most 120 characters |
| `width` | `640` | The most pixels wide, 320 to 1280: the picture is scaled down by a whole step to fit, keeping its shape |
| `fps` | `15` | Frames a second, 5 to 30 |
| `kbps` | `800` | The bitrate in kbit/s, 200 to 4000; the server lowers it to [`recordings_max_screen_kbps`](ref:setting/recordings_max_screen_kbps) (1500 unless set) |

- A frame is taken only while the REC sign was drawn; while the game is minimised nothing is
  recorded, and after ten seconds the recording ends (`hidden`).
- The player's own Windows encodes it (H.264). A game drawn in HDR is refused, as for
  screenshots.
- `recording.Kind` is `'screen'`. Its file is H.264 in fragmented MP4, about 360 MB an hour at
  800 kbit/s and 1.8 GB at 4000. A key frame comes every two seconds, and every part written
  ends a whole fragment, so a recording cut off still plays up to its last second. It plays in a
  desktop player and in a browser; in a page it plays where the player's Windows can decode
  H.264.
- The player's game sends it as fast as it records, at the lowest priority of their connection.
  A connection too slow for the bitrate ends it (`slow`).

### Without an H.264 encoder

Some PCs have no working H.264 encoder: a Windows N edition without its media features, and many
Wine or Proton setups. There the player's game records **Motion JPEG** instead of refusing: every
frame a whole JPEG picture, in the same fragmented MP4 file with the same name. It happens when
Windows' encoder cannot be made, and also when it starts but errs or gives nothing for three
seconds before the file's first part was written; the server's log says so for each recording.

- It keeps to the same bitrate, so the server's limits and the player's upload hold as for H.264.
  Motion JPEG takes many times H.264's bytes for the same picture, so the game gives up, in order,
  picture size (once, at the start), quality, then frames: at 800 kbit/s about 320 pixels wide,
  at 1500 about 640, never more than 15 frames a second. A resource that wants a sharper fallback
  asks a higher `kbps` (and the owner allows it with `recordings_max_screen_kbps`).
- [`recording:GetCodec()`](ref:method/Recording:GetCodec) says `'h264'` or `'mjpeg'` once the
  first part arrived (about a second in; nil before), and the file's `codec` says it afterwards.
  A voice recording's codec is `'opus'`.
- Every frame is a key frame, so a player can seek to any frame.
- It plays in desktop players (VLC, mpv) and ffmpeg, but not in a web browser. The server keeps
  the file as the player's game made it; to hand it to a browser, convert it outside the server,
  for example `ffmpeg -i replay.mp4 -c:v libvpx-vp9 replay.webm`.

```lua
Recording.OnEnded(function(recording, reason, file)
    if file and file.codec == 'mjpeg' then
        print(('%s was recorded without an H.264 encoder: convert it for a browser'):format(file.name))
    end
end)
```

## The files

A voice recording is an Ogg Opus file (mono, 48 kHz, about 14 MB an hour), a screen recording an
MP4 file, in your resource's own folder of recordings, apart from its [files](storage.md). Every part written is a whole file, so
a recording cut off (the player left, the server stopped) still plays. A voice recording plays in a page's
`<audio>` element and in any desktop player.

- [`Recording.List()`](ref:function/Recording.List) and
  [`Recording.GetInfo(name)`](ref:function/Recording.GetInfo) say what is kept.
- [`Recording.Read(name, offset, length)`](ref:function/Recording.Read) gives a piece of at most
  1 MiB, to hand on to a page or over [HTTP](http.md) a piece at a time.
- [`Recording.Delete(name)`](ref:function/Recording.Delete) deletes one (not while it records),
  and [`Recording.GetUsage()`](ref:function/Recording.GetUsage) says how much room they take.

The server's owner sets how much your resource may keep
([`recordings_max_resource_mb`](ref:setting/recordings_max_resource_mb), 1 GiB unless set; `0`
turns recordings off), how much every resource keeps together, how many recordings may run at
once and the most bitrate of a screen recording.

## Handle it with care

A recording is the player's voice or what was on their screen: personal data. Record only what your server needs, say why in
`reason` and on your server's page, delete what you no longer need, and never play a recording to
others as if the player were speaking now. Your game mode must work for a player who allows
nothing.

## See also

- [Screenshots of players](captures.md): asked and shown the same way.
- [Voice](voice.md): how players talk on your server.
