---
title: Player profiles
description: Ask for a player's ROME VI nickname, picture or email; the player decides what your server gets.
audience: developers
order: 22
section: Going further
---

# Player profiles

Every ROME VI player has a profile on the portal: a picture, a username, a nickname, an email
address and a few words about themselves. Your server can ask for some of it with
[`GetPlayerProfile`](ref:function/GetPlayerProfile). **The player decides**, field by field and
server by server, and the values always come from the portal, never from the player's PC.

FiveM has no equivalent: its identifiers name an account, they don't describe a person.

## Asking

```lua
AddEventHandler('romevi:playerSpawned', function()
    local player = source
    GetPlayerProfile(player, { 'nickname', 'avatar' }, function(profile, refused)
        if profile.nickname then
            print(('%s goes by %s'):format(GetPlayerName(player), profile.nickname))
        end
        if profile.avatar and profile.avatar ~= '' then
            SendNUIMessage(player, { action = 'avatar', url = profile.avatar })
        end
    end)
end)
```

- `fields` is a list of names, or one name.
- The callback runs once. `profile` holds the fields the player shares, with their values;
  `refused` lists every other field you asked for. `source` is the player inside it.
- A field the player shares but left empty is `''` (no picture, nothing about themselves).

| Field | What you get |
| --- | --- |
| `avatar` | An `https://` address of their picture on the portal, or `''` |
| `username` | Their portal username (unique, lowercase) |
| `nickname` | The name they chose to be called |
| `email` | Their email address, only while it is verified on the portal |
| `about` | What they wrote about themselves |

An unknown field is an error in your script. Everything else that goes wrong (see below) is an
answer with the fields refused.

## What the player sees

The first time your server asks for a field, the player decides. They see the same question in
two places at once, and answering either settles both:

- **In the game**, over the picture: your server's name as the portal lists it, a box for each
  field you asked for, **Share** and **Don't share**, and **Don't ask again for this server**.
  The email address carries a warning: with it, your server's owner can reach the player
  outside the game.
- **In the launcher**, which comes to the front with the same question.

The words are the player's language in the launcher. Your server names nothing in the prompt
itself: the server's name comes from the portal, so a server cannot pose as another.

A player who closes the prompt, or does not answer within **two minutes**, refuses the fields
they had not decided; you may ask again in a later play session. Your callback runs within
about two and a half minutes in every case.

## What is asked, and when

- A decision is kept per player, per server, per field. Once the player shared a field, every
  later call gets it at once, without asking.
- A field the player refused can be asked again, **once per play session** (each time their
  launcher joins your server). Asking twice in a session answers from the decision, at once.
- After **Don't ask again for this server**, the fields they did not share are refused at once
  until the player changes it on the portal.
- One call per player is with the portal at a time; the next one waits for it, so it sees what
  the player just decided.
- The player can change every decision later on the portal, under Privacy. Turning a field off
  stops future answers; what your server already got cannot be taken back.

## When everything is refused at once

The callback runs at once with every field you asked for refused (or with the decisions already
made) when:

- the server runs without a license, so it has no portal to ask;
- the player has no ROME VI account on this server (a sign-in without the portal);
- the portal does not see the player on your server. The portal knows where a player is from
  the server they joined in the launcher's server list. A server players join "On this PC",
  without its portal listing, gets no profile;
- the player's launcher is too old to show the prompt: then only decisions already made count.

## Handle it with care

A profile is personal. Ask for what your server uses, when it uses it, and say why on your
server's page. Keep what you store to what you need, and don't print profile values to the
console or your logs: ROME VI never logs them either.

## Reference

- [`GetPlayerProfile(player, fields, callback)`](ref:function/GetPlayerProfile)
- [Players](players.md): joining, spawning and what the server knows about a player.
