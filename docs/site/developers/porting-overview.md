---
title: Porting from another platform
description: Moving a resource to ROME VI from another multiplayer platform. Which guide fits yours, what changes whichever it is, and how to go about it.
audience: developers
order: 24
section: Moving over
---

# Porting from another platform

You have resources for another multiplayer platform and want them on a ROME VI server. No platform's
resource runs here as it is, and there is no layer that imitates another one: you write the resource
again against ROME VI's API. The ideas, the data, the pages and most of the server's logic come along.

Each guide below has a table from the calls you know to ours, both manifests side by side, a small
resource before and after, what has no counterpart, and a checklist.

## Which guide

| You come from | Your resource looks like this | How close it is | Guide |
| --- | --- | --- | --- |
| FiveM | `fxmanifest.lua`, client and server scripts, GTA V's names | The same ideas, another game: models, weapons, clothes and places are all different | [Porting from FiveM](porting.md) |
| VI:MP | `fxmanifest.lua`, client and server scripts in Lua, JavaScript or C#, `UiPrompt` and `Colshape` calls | The shape of a FiveM resource, with GTA VI's names already | [Porting from VI:MP](porting-vimp.md) |
| ZexM, called SixM before | `fxmanifest.lua`, calls that start with `SixM.` or `ZEX.` | The shape of a FiveM resource; the calls for vehicles, weapons and the world are already the server's | [Porting from ZexM (SixM)](porting-zexm.md) |
| FasterMP, also called SixM before | `resource.toml`, `.luau` scripts, `on`, `net.on`, `register_command` | Another style, but much of a resource is on the server already | [Porting from FasterMP](porting-fastermp.md) |
| AmericasM | `asmanifest.lua` or `resource.toml`, `easy.` calls or FiveM's names | An `easy` script is nearly one of ours; a full one has the shape of a FiveM resource | [Porting from AmericasM](porting-americasm.md) |
| LeonidaMP | `resource.json`, `registerCommand`, `onNet`, panels with `ui.open` | A small API with a home here for nearly every call | [Porting from LeonidaMP](porting-leonidamp.md) |

**Two projects were called SixM.** Look at the manifest: `resource.toml` with `.luau` scripts is FasterMP,
`fxmanifest.lua` with `SixM.` functions is ZexM.

**A FiveM resource that ran on one of them through a compatibility layer** is still a FiveM resource: use
the [FiveM guide](porting.md) for it, and your platform's guide for the calls you added.

The guides about other platforms were written in December 2026 from what each project shows in public. They
change quickly, so trust their own documentation about them over these pages. The names are there
only to say where you come from: ROME VI is not connected to any of these projects, and does not claim to
be compatible with them.

## What changes, wherever you come from

**A resource is one program, and it runs on the server.** Every platform above has client scripts as
well: files that run in each player's game. ROME VI has none. What yours did goes to one of four places:

| What the client script did | Where it goes |
| --- | --- |
| Changed something others see or that matters: health, a weapon, a car, a place | A method on the server: [`player:SetHealth(200)`](ref:method/Player:SetHealth), [`Vehicle.Create('airbus', position)`](ref:function/Vehicle.Create) |
| Called one of the game's natives now and then | [`player.Native`](ref:property/Player.Native), from the server script |
| Did something every frame, or read a key held down | An [in-game function](in-game-functions.md), written in the server script and run in the player's game |
| Showed something | A [page](pages.md), or what the game has itself: [`player:Notify('Saved')`](ref:method/Player:Notify), [menus, dialogs and prompts](interactions-and-menus.md), [text on the screen](screen-text.md) |

**There are no net events.** With no client script there is nothing to send events to or from. Most pairs of
"the client asks, the server answers" become one handler on the server. The events that stay are between
resources: [`Event.On(name, fn)`](ref:function/Event.On) and [`Event.Emit(name, ...)`](ref:function/Event.Emit).

**Handlers get objects.** There is no `source` and no player number to look up: the handler gets a `Player`,
with [`player.Id`](ref:property/Player.Id), [`player.Name`](ref:property/Player.Name) and methods. Vehicles, peds, objects, doors and menus are objects too.

**A position is one value.** `Vector3(x, y, z)`, never three numbers. Headings are degrees, and all times you
give are milliseconds unless a name says seconds.

**Nothing from a player's game is believed.** The server judges hits, seats, money and places. What a page or
an in-game function sends is the player's word: check it ([Security](security.md)).

**The language is Pluto**, a superset of Lua 5.5 ([Pluto](pluto.md)). Lua 5.4 code mostly runs as it is.
JavaScript, TypeScript and C# scripts have to be written again in Lua; JavaScript stays in pages.

**Names of the game's own things carry over only from GTA VI.** A `WEAPONSPEC_` weapon, a vehicle's name or a
place on this game's map from another GTA VI platform means the same here. Check each one against the
[game catalog](/catalog/vehicles). GTA V's names, hashes and coordinates mean nothing in this game.

## A resource in one file

What the end of a port often looks like: a prompt at a place, a price, a saved count, and no client script.

```toml
# manifest.toml
description = "A coffee stand"
version = "1.0.0"
scripts = ["server.lua"]
```

```lua
-- server.lua
local STAND = Vector3(-990.0, -2700.0, 20.0)
local PRICE = 4

Blip.Create(STAND, { label = 'Coffee', colour = 'yellow' })

Interaction.Create(STAND, {
    {
        id = 'coffee',
        label = 'Buy a coffee',
        data = { price = PRICE },
        action = function(player, interaction, option)
            if not player:RemoveCash(option.data.price) then
                player:Notify('You cannot pay for that.')
                return
            end
            local cups = (player:GetData('cups') or 0) + 1
            player:SetData('cups', cups, { persist = true })
            player:Notify('Coffee number ' .. cups .. '.')
        end,
    },
})
```

## How to go about it

1. **Check the licence.** You may port what you wrote yourself. For anyone else's resource, read its licence
   first: several of these platforms and many resources ask that changed versions stay under the same terms.
2. **Start with what others need.** Port the resource that keeps money, jobs or items first, then the ones that
   call it ([Resources together](resources-together.md)).
3. **Look whether the server does it already.** [Money](money.md), [clothing](characters.md),
   [personal vehicles](personal-vehicles.md), [voice](voice.md), [queues](joining.md),
   [values kept for a player](player-data.md) and [the phone](phone.md) are part of the API. A framework's
   resource for one of them may not need porting at all.
4. **List what the client script does** and put each line in the table above. What decides moves to the
   server first.
5. **Write the manifest and the server script**, with the table in your platform's guide.
6. **Move the data.** Export your old tables, change the player's identifier to [`player.Account`](ref:property/Player.Account), and import
   them into [Storage or the database](storage.md). Accounts of another platform are not ROME VI accounts:
   players have to tell you which one is theirs, for example with a code they enter once.
7. **Start it on a test server** and read the console: it names the file and the line. Then try it in the game,
   with two players for anything others should see.

The keys of the manifest are in [The manifest](manifest.md), all classes in [the API at a
glance](api-overview.md). The [docs' own MCP server](ai-dev-server.md) lets an AI assistant look up each name
instead of guessing it.
