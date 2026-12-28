---
title: Recordings of players
description: Record a player's microphone with player:RecordVoice or their game with player:RecordScreen; the player allows it in their launcher before they join, sees there what runs, and can end it.
audience: developers
order: 18
section: The shared world
---

# Recordings of players

[`player:RecordVoice(options)`](ref:method/Player:RecordVoice) records a player's microphone into
a file of your resource's on the server, for as long as your script, the player and the server's
limits allow. The player decides whether your server may, in their launcher, before they join; their
game refuses a recording they did not allow, whatever your server sends. Their launcher lists it for as
long as it runs. [`player:RecordScreen(options)`](ref:method/Player:RecordScreen) records the player's
game the same way ([below](#recording-the-game)). Your manifest names what for, and the player reads it:

```toml
# manifest.toml
[permissions]
microphone = "Leave a voicemail your friends hear later"
screen = "A replay of your race"
```

```lua
Command.Register('voicemail', function(player)
    local ok, recording = pcall(function()
        return player:RecordVoice():Await()
    end)
    if not ok then return 'No voicemail: ' .. tostring(recording) end
    Thread.Wait(10000)
    local file = recording:Stop():Await()
    return ('Saved %s: %.0f seconds'):format(file.name, file.seconds)
end)
```

## What the player decides, and when

Their launcher asks them once, before they join, together with everything else your server's resources
want ([Permissions](manifest.md#permissions)). They allow it for your server, for this visit, or not at
all; a no keeps nobody out. Nothing is asked while they play. A resource whose manifest does not name
`microphone` gets an error at the call.

## What the player sees and can do

- Nothing in the game shows that it records; their launcher said so when it asked.
- Their launcher lists every recording that runs, under **Settings › General › Privacy** (Home opens
  it over the game): your server's name, what is recorded and since when, and a button that ends it. A
  recording starts only once it is listed there.
- Their microphone is open only while they are at the game: it closes while another window is in front
  or a loading screen shows, and that time is missing from the file.
- Only the microphone they chose in the launcher is recorded, or Windows' default if they chose none.
  Another one is never taken in its place: the recording is refused, or ends (`microphone`). Voice chat
  goes on with Windows' default then, as always.
- Their microphone opens for the recording without the talk key. Nothing of it goes to other
  players: what they hear is still only what the player says with the talk key or the open
  microphone.
- A recording ends by itself after the time the server's owner allows (10 minutes unless set).
- Taking their answer back in the launcher ends a recording within a couple of seconds.
- A player who turned voice off, or plays on a server without voice, is not recorded.

## What your script gets

The promise resolves with a [`Recording`](ref:class/Recording) once the player's game started it,
and rejects with why not:

| Reason | What it means |
| --- | --- |
| `the player did not allow recording their microphone` (or `their game`) | They said no, or took their yes back |
| `the player was not asked about recording their microphone before joining; they are asked at their next join` | Your resource started, or came to name `microphone`, after they joined |
| `the player has no launcher to be asked about recording their microphone` | There is none (a bot), or it does not answer |
| `the player's game did not record: the player's game runs in a safe start, without ROME VI's drawing` | Their last starts failed, so this one leaves out what draws over the game. Once it reached the world, their next start is a normal one |

It also rejects when their voice is off or their microphone is not connected (a voice recording), the name is taken or not a name, recordings
are off or full on this server, as many are under way as the server allows, the player is being recorded
in the same way already, or their game does not answer within 30 seconds.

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
| `player` | The player ended it in their launcher |
| `revoked` | The player took their answer back in the launcher |
| `hidden` | They were away from the game for ten seconds (another window was in front, the game was minimised) |
| `length` | It ran as long as the server allows ([`recordings_max_minutes`](ref:setting/recordings_max_minutes)) |
| `slow` | The player's game could not send it as fast as it recorded |
| `microphone` | The microphone was unplugged, Windows got a new default one, or the player chose another in the launcher |
| `left` | The player left the server |
| `full` | The server's room for recordings is full |
| `failed` | Something else went wrong (their Windows refuses the microphone, they turned voice off, their launcher closed) |

## Recording the game

`player:RecordScreen(options)` records the game's picture as the player sees it, without any page
of your server's or the framework's (as a [screenshot](captures.md) is), and its sound, into an MP4
file. It is allowed, listed and ended as a voice recording is, as its own kind (`screen`): the player
answers for their game apart from their microphone, and both may run at once.

```lua
Command.Register('replay', function(player)
    local ok, recording = pcall(function()
        return player:RecordScreen({ fps = 30 }):Await()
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
| `width` | `640` | The most pixels wide, 320 to 1280: the picture is scaled down by a whole step to fit, keeping its shape |
| `fps` | `15` | Frames a second, 5 to 30 |
| `kbps` | `800` | The bitrate in kbit/s, 200 to 4000; the server lowers it to [`recordings_max_screen_kbps`](ref:setting/recordings_max_screen_kbps) (1500 unless set). The sound's 96 kbit/s come on top |
| `sound` | `true` | Whether it has [sound](#its-sound) |

- Frames are taken only while the player is at the game: none while another window is in front, and
  after ten seconds of that the recording ends (`hidden`).
- A page you show on the player's in-game phone or [in the world](world-pages.md) is part of the
  game's picture, so it is in the recording. Pages over the game are not.
- The player's own Windows encodes it (H.264) on the processor, whatever their graphics card. The
  encoder is tried before the recording starts; without one that works the game records
  [Motion JPEG](#without-an-h264-encoder). One that stops working later ends the recording
  (`failed`). The game goes on either way. A game drawn in HDR is refused, as for screenshots. Tested
  on Windows 11 with an NVIDIA card only; recordings of the game were never tried on Linux (Wine or
  Proton).
- `recording.Kind` is `'screen'`. Its file is H.264 and AAC in fragmented MP4, about 400 MB an hour at
  800 kbit/s and 1.8 GB at 4000. A key frame comes every two seconds, and every part written
  ends a whole fragment, so a recording cut off still plays up to its last second. It plays in a
  desktop player and in a browser; in a page it plays where the player's Windows can decode
  H.264.
- The player's game sends it as fast as it records, at the lowest priority of their connection.
  A connection too slow for the bitrate ends it (`slow`).

### Its sound

In a recording of the game are:

- the game's own sound, as the player's settings in the game make it;
- what your server's pages play, although their picture is not in it;
- the voices the player hears of **players who allowed your server to record their microphone**, as the
  player hears them: from where they stand, through their effect, as loud as they set them;
- the player's own voice while they talk, if they allowed their microphone too, and only from the
  microphone they chose.

Not in it are the voices of everyone else (the player goes on hearing them, and nothing in the recording
says that somebody spoke), other programs on their PC, and a [voice recording you
play](voice.md#playing-a-recording), unless you play it with `recordable = true`. An answer given or
taken back counts from the next moment on, also in the middle of a sentence. For voices to be in it,
your manifest names `microphone` beside `screen`:

```toml
# manifest.toml
[permissions]
screen = "A replay of your race"
microphone = "Your voice in the replay"
```

- Their Windows volume does not change it, and neither does muting the game in Windows.
- While the player is not at the game, there is no sound in it either: that time is silent.
- `recording.Sound` says whether it has sound. When the player's PC cannot record it, the picture is
  recorded without, and `recording.SilentReason` says why. `sound = false` leaves it out.

### Without an H.264 encoder

Some PCs have no working H.264 encoder, such as a Windows N edition without its media features. There
the player's game records **Motion JPEG** instead: every frame a whole JPEG picture, in the same
fragmented MP4 file with the same name, and with its sound beside it if that can be had. The server's
log says so for each recording.

- It keeps to the same bitrate, so the server's limits and the player's upload hold as for H.264.
  Motion JPEG takes many times H.264's bytes for the same picture, so the game gives up, in order,
  picture size (once, at the start), quality, then frames: at 800 kbit/s about 320 pixels wide,
  at 1500 about 640, never more than 15 frames a second. Measured on pictures of the game: at 800 kbit/s
  12 to 15 frames a second, coarse but with everything to be recognised; at 1500 a clear picture with 8 to
  13; at 4000 the same size with 15. A resource that wants a sharper fallback
  asks a higher `kbps` (and the owner allows it with `recordings_max_screen_kbps`).
- [`recording:GetCodec()`](ref:method/Recording:GetCodec) says `'h264'` or `'mjpeg'` once the
  first part arrived (about a second in; nil before), and the file's `codec` says it afterwards.
- Every frame is a key frame, so a desktop player can jump to any frame.
- It plays in [your pages](pages.md) in the game, in desktop players (VLC, mpv) and ffmpeg, but not
  in a web browser. The server keeps the file as the player's game made it; to hand it to a browser,
  convert it outside the server, for example `ffmpeg -i replay.mp4 -c:v libvpx-vp9 replay.webm`.
- It was tried on Windows 11 only, with an encoder that failed on purpose: never on a Windows N
  edition, Proton or Wine. An encoder that hangs instead of failing still refuses the recording.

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

In a [page](pages.md) in the game a recording of the game plays from its beginning to its end. It cannot jump there: setting
`currentTime` stops the picture, and `loop` does not begin again. To show it once more, set the video's `src`
anew. This holds for H.264 and Motion JPEG. Where a page needs to jump, make a plain MP4 of the file outside
the server first, without loss: `ffmpeg -i replay.mp4 -c copy -movflags +faststart plain.mp4`.

- [`Recording.List()`](ref:function/Recording.List) and
  [`Recording.GetInfo(name)`](ref:function/Recording.GetInfo) say what is kept.
- [`Recording.Read(name, offset, length)`](ref:function/Recording.Read) gives a piece of at most
  1 MiB, to hand on to a page or over [HTTP](http.md) a piece at a time.
- [`Recording.Delete(name)`](ref:function/Recording.Delete) deletes one (not while it records),
  and [`Recording.GetUsage()`](ref:function/Recording.GetUsage) says how much room they take.
- [`VoicePlayback.Play(name, options)`](ref:function/VoicePlayback.Play) plays a voice
  recording to players through voice: a voicemail to the friend it was left for, or a radio
  message placed in the world ([Playing a recording](voice.md#playing-a-recording)).

The server's owner sets how much your resource may keep
([`recordings_max_resource_mb`](ref:setting/recordings_max_resource_mb), 1 GiB unless set; `0`
turns recordings off), how much every resource keeps together, how many recordings may run at
once, how long one runs and the most bitrate of a screen recording. Nothing deletes a recording by
itself: your resource does.

## Handle it with care

A recording is the player's voice or what their game showed: personal data. Record only what your
server needs, say why in the manifest and on your server's page, and delete what you no longer need. When
you play a voice to others, say that it is a recording: their game does not. Your game mode must work for a player who allows
nothing.

## See also

- [Screenshots of players](captures.md): asked and shown the same way.
- [Voice](voice.md): how players talk on your server.
