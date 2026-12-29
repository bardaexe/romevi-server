---
title: Interactions, menus and notices
description: The game's own prompts, list menu, questions, notices and objective line, driven by the server.
audience: developers
order: 30
section: The shared world
---

# Interactions, menus and notices

A resource can use the game's own UI, in the game's own look, without a page of its own:

- **Interactions**: "press E to buy a coffee" at a place, on a vehicle, ped or object, or on a
  player, each option on a button of its own, with the player's own keys.
- **Menus**: a list of items in the game's list menu, with prices, descriptions, categories and
  greyed rows.
- **Dialogs**: a question with up to five answers.
- **Notices**: the game's toasts, tips, cards and banners, and its objective line.

To put pages of your own in the game's pause (Esc) menu, with switches, gauges and choices each
player sets for themselves, see [The pause menu](pause-menu.md). To let players switch between characters of
yours on the story's own key, see [The character switcher](character-switcher.md).

The server decides everything. A player's game shows what the server sends and reports only
what the player did: "interaction 12 was used", "row 3 of menu opening 40 was chosen". The server
checks each report (does it exist, may this player see it, are they alive and near enough, is it
the menu they were sent) before your hook runs. A modified game cannot use an interaction that
is not there, from across the map, or choose a row it was not shown.

None of this has been tried in the game yet. Each part works on this build of the game only:
a player whose game cannot show one (another build) is not sent it, and the calls that need it
answer `false, 'unsupported'`.

## Interactions

```lua
local counter = Interaction.Create(Vector3(-990.0, -2700.0, 20.0), {
    {
        id = 'buy_coffee',
        label = 'Buy a coffee',
        data = { price = 4 },
        action = function(player, interaction, option)
            if player:RemoveCash(option.data.price) then
                player:Notify('Here you go.')
            end
        end,
    },
    {
        id = 'rob',
        label = 'Rob the till',
        canInteract = function(player)
            return player:GetWeapon() ~= nil
        end,
        action = function(player)
            print(player.Name, 'robs the till')
        end,
    },
})
```

The first argument is what it is on, the second a **list of options**: what a player can do there.

Players see them the game's own way, each option on a button of its own:

- **On a person** (a ped or another player) the options are in the game's focus: the player goes near, holds the
  focus button, and the options stand there. That holds for a single option too. Someone who is dead or
  in a vehicle cannot be focused on: their options show as on a thing.
- **On a vehicle, an object or at a place** the options stand there directly, with nothing to hold.
  On a vehicle they stand on the side the player is at, unless you give an `offset`.

The player presses a button to choose, or holds it when the option has a `hold`. Options come and go while
they are looked at, and each keeps its button.

| Where | Buttons on a PlayStation pad | On an Xbox pad |
| --- | --- | --- |
| On a person, holding L2 (LT) | Cross, Square, Triangle, Circle | A, X, Y, B |
| On a thing or at a place | Triangle, Cross, Square | Y, A, X |
| With `facing = false` and in an area | Cross, Square, Triangle, Circle | A, X, Y, B |

The options go on the buttons in this order. On a keyboard and mouse the game shows the keys the player has set for the same actions, and the
pictures change with the device in use. With **more options than buttons** the last button says "More" and turns the page.

While a person has options of yours, what the game itself offers for them (greet, threaten, rob) is off. It comes
back when yours are gone.

**Players need the mod that comes with this version of the server for a button for each option.** An older
mod shows one prompt for several options, `Interact` or the interaction's `label`, and its press opens the game's
list menu with them. Your resource does not have to do anything for it.

An option:

| Key | Default | Meaning |
| --- | --- | --- |
| `id` | made up | Its name in your code: a string or a whole number, once in an interaction. |
| `label` | | The words, 1 to 60 bytes. |
| `description` | | Why it is greyed: shown after the label while `enabled` is `false`, up to 120 bytes. The game shows 60 bytes of both together, so keep it short. |
| `canInteract` | | A function: whether this player may use it ([below](#who-may-use-an-option)). |
| `action` | | A function: what happens when a player uses it. It runs on the server and may wait. |
| `data` | `{}` | A table with whatever you want to keep with it. It never leaves the server. |
| `hold` | `0` | 0 for a press, or 200 to 10000 milliseconds the player holds the button. |
| `radius` | `1.5` | How near a player must be, 0.5 to 10 metres. On every vehicle 3, counted from its middle. |
| `enabled` | `true` | `false` shows it greyed, and it cannot be used. To hide one, use `canInteract` or `visibleTo`. |
| `visibleTo` | everyone | A player or a list of players who see it. |
| `onFoot` | `true` | Hidden from players in a vehicle. |

What counts for the whole interaction goes in a third table:
`Interaction.Create(target, options, { offset = Vector3(0.0, 0.5, 1.0), label = 'Counter' })`.

| Setting | Default | Meaning |
| --- | --- | --- |
| `label` | | What several options are called as a whole: the name in the focus on a person. Things and places show none. |
| `offset` | | On a vehicle, ped, object, player or a model's object: where on it, in metres to its right, its front and up. It turns with it. |
| `facing` | `true` | `false` shows it as a button prompt while the player is in reach, wherever they look. |
| `bucket` | every bucket | A routing bucket. |
| `enabled` | `true` | Shown at all. |
| `visibleTo` | everyone | A player or a list of players who see it. |

`action`, `canInteract` and the hook are given the player, the interaction, the option and what it
is on:

```lua
action = function(player, interaction, option, target)
    print(player.Name, option.id, option.data.price, target)
end
```

`target` is the vehicle, ped, object, player or area, or the place as a `Vector3`. An error in an `action`
is written to the log with your resource, the interaction and the option's id.

### What it can be on

| Call | Where players see it |
| --- | --- |
| `Interaction.Create(position, options)` | At a place, a `Vector3`. |
| `Interaction.Create(entity, options)` | On a shared vehicle, ped or object. |
| `Interaction.Create(player, options)` | On a player: the others see it. |
| `Interaction.Create(area, options)` | Everywhere in an [`Area`](ref:class/Area), as a button prompt. |
| [`Interaction.CreateOnEvery(kind, options)`](ref:function/Interaction.CreateOnEvery) | On every shared `'Vehicle'`, `'Ped'` or `'Object'`, or every other `'Player'`: the four nearest in reach. |
| [`Interaction.CreateOnModel(model, options)`](ref:function/Interaction.CreateOnModel) | On every object, vehicle and ped of a model ([below](#on-every-object-of-a-model)). |

```lua
Interaction.CreateOnEvery('Vehicle', {
    {
        id = 'lock',
        label = 'Lock or unlock',
        canInteract = function(player, interaction, option, vehicle)
            return vehicle:GetData('owner') == player.Id
        end,
        action = function(player, interaction, option, vehicle)
            vehicle:SetLocked(not vehicle:IsLocked())
        end,
    },
})
```

For one part of a vehicle or a ped, such as its boot, use `offset`.

### Who may use an option

`canInteract` answers whether a player may use the option now. Only `true` is a yes. It runs on the
server, so your own tables, a player's job or their cash are at hand and nobody can fake the answer.

It is not asked every frame:

- when the player comes within 4 m of the option's radius, so the answer is there when they arrive;
- again each second while they are near;
- and always once more right before `action`. A no then means nothing happens, and the option goes.

Until the first answer the option is hidden. When something it looks at changed and players should see it right away,
call [`interaction:Refresh()`](ref:method/Interaction:Refresh).

Keep it short: compare values you have. It cannot wait, so read from the database before and keep the
result. One that raises an error, waits or runs too long is a no: the log says so once, and it is asked again
ten seconds later. All `canInteract` of a server share a small part of its time. When there are more
questions than fit, the answers get older than a second; the server doesn't get slower.

### Changing one

| Call | Returns | Meaning |
| --- | --- | --- |
| [`interaction:GetOptions()`](ref:method/Interaction:GetOptions) | `InteractionOption[]` | Its options, in order. |
| [`interaction:GetOption(id)`](ref:method/Interaction:GetOption) | `InteractionOption?` | One of them. Its `data` may be changed in place. |
| [`interaction:AddOption(option)`](ref:method/Interaction:AddOption) | `InteractionOption?` | One more, last in the list. |
| [`interaction:SetOption(id, changes)`](ref:method/Interaction:SetOption) | `boolean` | Changes what is given: words, `hold`, `canInteract` and so on. `false` takes a function away. |
| [`interaction:RemoveOption(id)`](ref:method/Interaction:RemoveOption) | `boolean` | Takes one away. |
| [`interaction:SetLabel(text)`](ref:method/Interaction:SetLabel) | `boolean` | New words for its one option, or what several are called; the games showing it follow. |
| [`interaction:SetLabelFor(player, text)`](ref:method/Interaction:SetLabelFor) | `boolean` | Other words for one player; `nil` gives them the interaction's own again. |
| [`interaction:SetEnabled(on)`](ref:method/Interaction:SetEnabled) | `boolean` | Shows it, or hides it from everyone. |
| [`interaction:SetEnabledFor(player, on)`](ref:method/Interaction:SetEnabledFor) | `boolean` | Shows it to one player, or hides it from them; `nil` follows `SetEnabled` again. |
| [`interaction:SetVisibleTo(players)`](ref:method/Interaction:SetVisibleTo) | `boolean` | Only these players see it; `nil` for everyone. |
| [`interaction:SetBucket(bucket)`](ref:method/Interaction:SetBucket) | `boolean` | Only players in this routing bucket see it. |
| [`interaction:Delete()`](ref:method/Interaction:Delete) | `boolean` | Takes it away from every game. |

[`Interaction.Get(id)`](ref:function/Interaction.Get) and [`Interaction.All()`](ref:function/Interaction.All)
find this resource's interactions.

### One hook for all

[`Interaction.OnUsed(interaction, player, position, option, target)`](ref:hook/Interaction.OnUsed) runs
after the option's `action`, for every interaction of this resource. Use it when many share what they do:

```lua
Interaction.OnUsed(function(interaction, player, position, option)
    print(player.Name, 'used', option.id, 'at', position)
end)
```

Both run only when the server agreed: the interaction is there and enabled, that player may see it,
`canInteract` said yes, they are spawned, alive, on foot when it asks, within the radius (and 2 m of slack)
by the server's own place for them, and the hold (at least 250 ms) has passed since their last use
of it.

An interaction goes when its vehicle, ped, object, player or area goes, and all of a resource's go
when it stops. A game is sent the 64 nearest within 60 m. The owner sets how many a server and a
resource may have with `interaction_limit` and `interaction_resource_limit` in `server.toml` (2048
and 256).

### On every object of a model

[`Interaction.CreateOnModel`](ref:function/Interaction.CreateOnModel) puts one prompt on every object
of a model: every cash machine, every bin. A player sees it on the nearest one in reach.

```lua
-- Where on the machine its screen is: right, front, up.
local SCREEN = Vector3(0.0, 0.3, 1.2)
local MACHINES = { 'the_first_model', 'the_second_model' }   -- your models' names

for _, model in ipairs(MACHINES) do
    Interaction.CreateOnModel(model, { { id = 'use', label = 'Use the machine' } }, { offset = SCREEN })
end

Interaction.OnUsed(function(interaction, player, position, option)
    print(player.Name, 'used', option.id, 'at', position)
end)
```

The player's game finds the objects, because the server does not know what stands on the map. So
`position` is what that game says, and the server checks only that the player is there: a modified game
could claim a machine where none is. When that matters, compare `position` with places you know. For a
menu there, pass it: `menu:Open(player, { at = position })`. Only objects the game keeps as objects count;
a thing that is part of a building does not. Shared vehicles and peds of the model have the prompt too. A game has at most 64 of these, the first made.

The server doesn't know who is near such an object. So `canInteract` is asked about every player, every
five seconds and without a `target`, and once more with the place right before `action`.

## Menus

```lua
local menu = Menu.Create({
    title = 'Coffee',
    items = {
        { id = 'espresso', label = 'Espresso', price = 4 },
        { id = 'latte', label = 'Latte', price = 6, description = 'With milk.' },
        { id = 'beans', label = 'Beans', price = 12, category = 'Take home' },
    },
})

Command.Register('coffee', function(player)
    if not player then return end
    menu:Open(player)
end)

Menu.OnSelected(function(m, player, selection)
    if m ~= menu then return end
    player:Notify('One ' .. selection.item.label .. '.')
    menu:Close(player)
end)
```

A menu is made once and opened for players. A player sees the rows in the game's list menu and
moves with the game's menu buttons. Items with a `category` sit under a row of that name that
opens them; back returns. Back on the first list closes the menu. A page shows what fits, and
moving past its last row turns to the next.

| Call | Returns | Meaning |
| --- | --- | --- |
| [`Menu.Create(options)`](ref:function/Menu.Create) | `Menu` | A new menu: `title`, `items` (at most 256), `currency` (`'$'`), `style`. |
| [`menu:Open(player, options?)`](ref:method/Menu:Open) | `true`, or `false` and why | Opens it for a player, replacing what they had open. |
| [`menu:Close(player?)`](ref:method/Menu:Close) | `boolean` | Closes it for one player, or for everyone. |
| [`menu:SetItems(items)`](ref:method/Menu:SetItems) | `boolean` | New items; the players who have it open see them. |
| [`menu:SetItem(id, changes)`](ref:method/Menu:SetItem) | `boolean` | Changes one item's label, description, price or greyed state. |
| [`menu:IsOpenFor(player)`](ref:method/Menu:IsOpenFor) | `boolean` | Whether a player has it open. |
| [`Menu.GetOpen(player)`](ref:function/Menu.GetOpen) | `Menu?` | This resource's menu a player has open. |
| [`menu:Delete()`](ref:method/Menu:Delete) | `boolean` | Closes it everywhere and forgets it. |

An item has an `id`, a `label` and may have a `description`, a `price` (a whole number shown
after the currency: only text, it takes no money; take it in the hook with
[`player:RemoveCash`](ref:method/Player:RemoveCash)), a `category`, `disabled` (greyed, never
chosen) and `data`. A game is sent only what a row shows: never the id or the data.

`menu:Open` takes `at` (where the menu hangs: a `Vector3`, a vehicle, ped, object, player or an
`Interaction`; it closes when the player goes more than 5 m from it), `highlight` (an item's id)
and `perPlayer` (changes to items for this player only, by id: their own prices, their own greyed
rows). It answers `false` and why when the player is gone, dead, not spawned, too far, or their
game cannot show the list menu (`'unsupported'`). The style `'shop'`, the game's shop screen, is
not available yet: opening it answers `false, 'unsupported'`.

The hooks:

- [`Menu.OnSelected(menu, player, selection)`](ref:hook/Menu.OnSelected): the player chose an
  item. `selection.item` is the server's own item as that player was shown it, `data` included;
  `selection.index` its place (1 the first). The menu stays open.
- [`Menu.OnHighlighted(menu, player, selection)`](ref:hook/Menu.OnHighlighted): the player moved
  to an item, at most five times a second; for a preview.
- [`Menu.OnClosed(menu, player, reason)`](ref:hook/Menu.OnClosed): `'back'`, `'script'`,
  `'replaced'`, `'too-far'`, `'died'`, `'left'`, `'busy'` (the game's own menu, map or pause
  menu took over) or `'deleted'`.

While a menu is open, attacking, aiming, entering a vehicle, the phone and the use key do
nothing. Each time you change a menu's items, the open copies get a new serial: a choice the
player made on the rows before is ignored.

## Dialogs

```lua
Command.Register('sell', function(player)
    if not player then return end
    local asked = Dialog.Ask(player, {
        title = 'Garage',
        text = 'Sell your car for $5000?',
        choices = { 'Sell', 'Keep it' },
    })
    if asked and asked:Await() == 1 then
        player:Notify('Sold.')
    end
end)
```

[`Dialog.Ask(player, options)`](ref:function/Dialog.Ask) asks one question: `title`, `text`, up to
five `choices`, and a `timeout` in milliseconds. It returns a promise of the choice's number (1
the first), or nil when the player backed out, it timed out, was closed with
[`Dialog.Close(player)`](ref:function/Dialog.Close) or replaced. When the player cannot be asked
now it returns `false` and why. When the player leaves, a thread waiting on the answer just ends.

The choices are shown in the game's list menu with the text on a card. A dialog and a menu share
the list: asking closes a menu (`'replaced'`), and opening a menu answers a dialog with nil.

## Notices and the objective

```lua
Player.OnSpawned(function(player)
    player:Notify('Welcome to the server.', { kind = 'card', title = 'Hello', duration = 6000 })
    player:SetObjective('Find the coffee shop')
end)
```

| Call | Returns | Meaning |
| --- | --- | --- |
| [`player:Notify(text, options?)`](ref:method/Player:Notify) | `true`, or `false` and why | A notice of the game's own. |
| [`player:ClearNotices(kind?)`](ref:method/Player:ClearNotices) | `true`, or `false` and why | Takes down the notices shown, of one kind or all. |
| [`player:SetObjective(text?)`](ref:method/Player:SetObjective) | `true`, or `false` and why | The line that says what to do now; nil clears it. |

The kinds are the game's own, each in its own place:

| `kind` | What it is | What it has room for |
| --- | --- | --- |
| `'tip'` (the default) | The game's help box, at the top left. A `title` is a bold line over the text. | The whole text, over as many lines as it takes. |
| `'toast'` | A line of the game's feed, at the right. No title. | The whole text, over as many lines as it takes. |
| `'card'` | A box at the top right with a title. | A title of about 20 letters and a text of about 44. |
| `'big'` | A headline in the middle of the screen, with a line under it. | A headline of about 24 letters. The line under it wraps. |
| `'banner'` | The game's words for a place the player comes to: the `title`, or the text without one. | About 40 letters. |

A text is never cut: when a `'card'`, a `'big'` or a `'banner'` has no room for it, the player gets
it as a `'tip'`. A text is at most 200 letters, and a title at most 60 bytes.

The table is for the game's normal text size. A player can set larger letters in the game's settings,
and each kind has less room then: a `'card'` comes as a `'tip'` sooner, and a long `'tip'` or
`'toast'` comes in parts, one after the other. You don't have to do anything for that.

- **A new line** in the text is a new line on the screen.
- **Letters.** Letters the game's own fonts don't have, such as Hebrew, show as empty boxes.
- **`<`, `>` and `&`** are shown as they are: a text cannot bring markup of its own.
- **A `~`** is shown as `-`, except in the game's own marks: `~b~` before and after bold words, and
  `~INPUT_SPRINT~` and the like for the player's own key or button.
- **How long.** `duration` is 1000 to 30000 milliseconds. Without it a notice stays as long as the
  game keeps that kind, and a long text long enough to be read.
- **Several at once.** A player gets at most ten notices a second; past that `Notify` answers
  `false, 'limit'`. For news that comes in quick succession use `'toast'`: the feed is a list.
- **The player's settings.** The game's settings can turn its help and its feed off. A `'tip'` is
  then shown at the top right, a long one in parts, one after the other. A `'toast'` is not shown.

## What the player sees

The words are yours; the look, the sounds and the keys are the game's. Interactions show the
player's own key for the game's "use" action, or their pad's button. Menus follow the game's menu
buttons. Nothing here needs a page, and nothing is drawn over the game.
