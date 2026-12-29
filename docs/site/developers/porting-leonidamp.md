---
title: Porting from LeonidaMP
description: Moving a LeonidaMP resource (resource.json, Lua or JavaScript) to ROME VI's API. The calls and events side by side, panels as menus and pages, a before and after, and a checklist.
audience: developers
order: 25
section: Moving over
---

# Porting from LeonidaMP

For resources with a `resource.json` and Lua or JavaScript scripts that use `on`, `onNet` and `registerCommand`.
The API is small, and nearly all of its server side has a direct home here.

This page follows LeonidaMP's public documentation of December 2026. Read [what changes wherever you come
from](porting-overview.md#what-changes-wherever-you-come-from) first.

## What stays the same

- The game is the same one: its models, weapons and places carry over.
- Commands with `source, args, raw`, timers in milliseconds, values saved by key for each resource.
- A handler that returns `false` refuses what is about to happen.
- A shop's list that the game draws itself, opened and answered on the server.
- What a game sends is checked on the server.

## What is different

- **No client scripts**, so no `onNet`, `emitClient` or `emitServer`.
- **Lua only on the server.** A JavaScript script is written again in Lua (Pluto).
- **Resources can call each other**, not only send events: [`Resource.Export`](ref:function/Resource.Export) and [`Resource.Import`](ref:function/Resource.Import).
- **There is a database** for resources, beside saved values: SQLite, or the one the owner chose ([Storage and the database](storage.md)).
- **Natives are called by name**, `Native.Entity.GET_ENTITY_HEALTH(ped)`, without a hash or a signature.
- **The server can change the world**: vehicles, peds, objects, doors, weapons, health, time and weather have
  methods, so a client script that did it with natives is often one line.
- **The screen**: lists and questions are the game's own menus and dialogs; free layouts are web pages.

## The manifest

```json
{
  "description": "A tea stand",
  "version": "1.0.0",
  "server_scripts": ["server.lua"],
  "client_scripts": ["client/main.lua"]
}
```

```toml
# manifest.toml
description = "A tea stand"
version = "1.0.0"
scripts = ["server.lua"]
```

| `resource.json` | `manifest.toml` | Note |
| --- | --- | --- |
| `description`, `version` | the same names | |
| `server_scripts` | [`scripts`](ref:manifest/scripts) | `.lua` files. |
| `client_scripts` | none | |
| none | [`ui_page`](ref:manifest/ui_page), [`files`](ref:manifest/files), [`dependencies`](ref:manifest/dependencies) | For a page, its files, and the resources that must start first. |

## The calls

### On the server

| LeonidaMP | ROME VI | Note |
| --- | --- | --- |
| `on(name, fn)`, `emit(name, ...)` | [`Event.On(name, fn)`](ref:function/Event.On), [`Event.Emit(name, ...)`](ref:function/Event.Emit) | For your own events, between resources. |
| `registerCommand(name, fn, restricted)` | [`Command.Register(name, fn, { restricted = true })`](ref:function/Command.Register) | `fn(player, args, raw)`; `player` is nil for the console. |
| `setTimeout(fn, ms)`, `setInterval(fn, ms)` | [`Timer.After(ms, fn)`](ref:function/Timer.After), [`Timer.Every(ms, fn)`](ref:function/Timer.Every) | The time comes first. |
| `clearTimer(id)` | [`timer:Cancel()`](ref:method/Timer:Cancel) | |
| `onTick(fn)` | [`Server.OnTick(fn)`](ref:hook/Server.OnTick) | A timer is nearly always enough. |
| `getResourceName()` | [`Resource.Name`](ref:property/Resource.Name) | |
| `getPlayers()`, `getPlayerName(id)` | [`Player.All()`](ref:function/Player.All), [`player.Name`](ref:property/Player.Name) | |
| `getPlayerPosition(id)`, `getPlayerHealth(id)` | [`player:GetPosition()`](ref:method/Player:GetPosition), [`player:GetHealth()`](ref:method/Player:GetHealth) | |
| `isPlayerAdmin(id)` | [`player:IsAdmin()`](ref:method/Player:IsAdmin) | Or a finer right: [`player:IsAllowed(object)`](ref:method/Player:IsAllowed). |
| `getAppearance(id)` | [`player:GetSkin()`](ref:method/Player:GetSkin) | [`player:SetSkin(skin)`](ref:method/Player:SetSkin) changes it. |
| `kickPlayer(id, reason)` | [`player:Kick(reason)`](ref:method/Player:Kick) | |
| `sendChat(target, text)` | [`player:Notify(text)`](ref:method/Player:Notify) | There is no built-in chat. With the example resource `chat`: [`Resource.Import('chat').Send(player, 'Server', text)`](ref:function/Resource.Import). |
| `announce(text)` | [`player:Notify(text)`](ref:method/Player:Notify) for each of [`Player.All()`](ref:function/Player.All) | |
| `kvpGet(key)`, `kvpSet(key, value)`, `kvpDelete(key)` | [`Storage.Get(key)`](ref:function/Storage.Get), [`Storage.Set(key, value)`](ref:function/Storage.Set), [`Storage.Set(key, nil)`](ref:function/Storage.Set) | |
| `map.marker({ x, y, z, colour, label })` | [`Blip.Create(position, options)`](ref:function/Blip.Create) | [`Marker.Create(position, options)`](ref:function/Marker.Create) draws one in the world. |
| `map.destination(id, x, y, z)` | a waypoint | [The player's waypoint](blips-and-markers.md#the-players-waypoint). |
| `map.clear()` | [`blip:Delete()`](ref:method/Blip:Delete) | A resource's blips go when it stops. |

### In the game

| LeonidaMP | ROME VI | Note |
| --- | --- | --- |
| `emitServer`, `emitClient`, `onNet` | none | A page: [`Nui.call(name, data)`](ref:page/call) and [`Nui.Send(player, data)`](ref:function/Nui.Send). An in-game function: [`Server.Report(data)`](ref:function/Server.Report@ingame) and [`task:Send(data)`](ref:method/Task:Send). |
| `onKey(key, fn)` | [`Key.OnPressed(key, fn)`](ref:hook/Key.OnPressed) | On the server: `fn(player)`. |
| `isKeyDown(vk)` | [`Key.IsDown(key)`](ref:function/Key.IsDown@ingame) | In an in-game function. |
| `notify(text)` | [`player:Notify(text)`](ref:method/Player:Notify) | |
| `drawText(text, x, y, ...)` in `onTick` | [`ScreenText.Set(name, text, options)`](ref:function/ScreenText.Set) | In an in-game function; it stays until you change it, so no frame loop. |
| `getLocalPlayer()`, `getPlayerPed()` | `player` on the server, `Native.Player.PLAYER_PED_ID()` in an in-game function | |
| `invokeNative(hash, signature, ...)` | `Native.<Domain>.<NAME>(...)`, or [`player.Native`](ref:property/Player.Native) from the server | [Natives](natives.md). |
| `getTime()` | [`Timer.Now()`](ref:function/Timer.Now) | |

### Panels

| LeonidaMP | ROME VI | Note |
| --- | --- | --- |
| `ui.open` with a `list` | [`Menu.Create(options)`](ref:function/Menu.Create), [`menu:Open(player)`](ref:method/Menu:Open) | The game's own list menu, with prices and groups. |
| `ui.open` with a text and buttons | [`Dialog.Ask(player, options)`](ref:function/Dialog.Ask) | One question, up to five choices. |
| `ui.open` with inputs, sliders or a layout | a [page](pages.md) with [`Nui.SetFocus(player, true, true)`](ref:function/Nui.SetFocus) | HTML, CSS and JavaScript. |
| `ui.open` as a HUD, `panel:set` | a page with [`Nui.Send(player, data)`](ref:function/Nui.Send), or `ScreenText` | |
| `onSelect`, `onClick` | [`Menu.OnSelected(fn)`](ref:hook/Menu.OnSelected), the answer of [`Dialog.Ask`](ref:function/Dialog.Ask), [`Nui.OnCallback(name, fn)`](ref:hook/Nui.OnCallback) | |
| `ui.close(player, id)` | [`menu:Close(player)`](ref:method/Menu:Close), [`Dialog.Close(player)`](ref:function/Dialog.Close) | |

## The events

| LeonidaMP | ROME VI | Note |
| --- | --- | --- |
| `playerJoined` | [`Player.OnJoining(fn)`](ref:hook/Player.OnJoining) | [`Player.OnSpawned(fn)`](ref:hook/Player.OnSpawned) for what needs them in the world. |
| `playerDropped` | [`Player.OnLeft(fn)`](ref:hook/Player.OnLeft) | `fn(player, reason)`. |
| `playerDamage`, returning `false` | [`Player.OnDamaged(fn)`](ref:hook/Player.OnDamaged), returning `false` | `fn(player, hit)`: the player who is hit comes first; `hit.attacker` is who did it. |
| `playerKilled`, `playerSpawned` in the client | [`Player.OnDied(fn)`](ref:hook/Player.OnDied), [`Player.OnSpawned(fn)`](ref:hook/Player.OnSpawned) | On the server, for everyone. |
| `chatMessage` | none | Change the example resource `chat`. |
| `markerPlaced`, `markerRemoved`, `destinationSet` | none | |
| `leonida:freeroam` | none | There is no built-in menu that hands out weapons and cars. What the game itself offers is switched with [`player:SetGameSystem(name, enabled)`](ref:method/Player:SetGameSystem) ([Game systems](game-systems.md)). |

## Before and after

A tea stand that sells from a list and counts what it sold. On LeonidaMP:

```lua before
-- server.lua
local teas = { green = "Green tea", mint = "Mint tea" }

registerCommand("tea", function(source)
    ui.open(source, {
        id = "tea", title = "Tea stand", focus = true,
        children = {
            { type = "list", id = "teas", rows = 2,
              items = {
                  { id = "green", label = teas.green, right = "$3" },
                  { id = "mint", label = teas.mint, right = "$4" },
              },
              onSelect = function(player, id)
                  if not teas[id] then return end
                  kvpSet("sold", (kvpGet("sold") or 0) + 1)
                  sendChat(player, "One " .. teas[id] .. ". Sold so far: " .. kvpGet("sold"))
                  ui.close(player, "tea")
              end },
        },
    })
end, false)
```

On ROME VI, where the stand can also take the money:

```lua
local stand = Menu.Create({
    title = 'Tea stand',
    items = {
        { id = 'green', label = 'Green tea', price = 3 },
        { id = 'mint', label = 'Mint tea', price = 4 },
    },
})

Command.Register('tea', function(player)
    if player then stand:Open(player) end
end)

Menu.OnSelected(function(menu, player, selection)
    if menu ~= stand then return end
    if not player:RemoveCash(selection.item.price) then
        player:Notify('You cannot pay for that.')
        return
    end
    local sold = (Storage.Get('sold') or 0) + 1
    Storage.Set('sold', sold)
    player:Notify('One ' .. selection.item.label .. '. Sold so far: ' .. sold)
    menu:Close(player)
end)
```

## What has no counterpart

- **Panels described as data** with inputs, sliders and toggles. Use a menu or a dialog, or write a page.
- **JavaScript on the server.**
- **Events for the waypoint and marks a player sets on their map.**
- **A built-in chat** and its `chatMessage` event.
- **Calling a native by its hash.** Find its name in the reference; one that is not there is not available.

## Checklist

1. Write `manifest.toml` in place of `resource.json`.
2. Rewrite `.js` scripts in Lua.
3. Fold each `emitServer` and `onNet` pair into one handler on the server.
4. Swap the arguments of timers: the time first, then the function.
5. In damage handlers, swap attacker and victim.
6. Choose for each panel: a menu, a dialog or a page.
7. Look up each native by name, and drop those a method replaces.
8. Start it, read the console, and try it with two players.
