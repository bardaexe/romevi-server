---
title: The pause menu
description: Entries and pages of your own in the game's pause (Esc) menu, with buttons, switches, gauges and choices each player sets for themselves.
audience: developers
order: 32
section: The shared world
---

# The pause menu

A resource can add pages to the menu a player opens with Esc, made of the game's own rows and in
the game's own look. Two classes do it:

- a [`PausePage`](ref:class/PausePage) is a page: headings with rows under them;
- a [`PauseEntry`](ref:class/PauseEntry) puts one to six pages in the menu and says who sees them.

```lua
local page = PausePage.Create({
    title = 'Garage',
    sections = {
        { title = 'My car', rows = {
            { id = 'bring', kind = 'action', label = 'Bring my car', description = 'Costs $50.' },
            { id = 'lock', kind = 'toggle', label = 'Lock when I leave', value = true },
            { id = 'colour', kind = 'choice', label = 'Colour', choices = { 'Red', 'Blue', 'Black' } },
            { id = 'horn', kind = 'slider', label = 'Horn volume', value = 5 },
            { id = 'owned', kind = 'text', label = 'Cars owned: 3' },
        } },
    },
})
PauseEntry.Create({ label = 'Garage', pages = { page } })

PausePage.OnSelected(function(shown, player, selection)
    if shown == page and selection.row.id == 'bring' then player:Notify('On its way.') end
end)

PausePage.OnChanged(function(shown, player, change)
    if change.row.id == 'lock' then
        player:SetData('garage.lock', change.value, { persist = true })
    end
end)
```

None of this has been tried in the game yet. It works on the build of the game ROME VI supports
only: on another, a player simply does not see your pages, and the calls that need their game
answer `'unsupported'`.

## Where a player sees it

[`entry:GetPlacement(player)`](ref:method/PauseEntry:GetPlacement) says it, and your script works
the same either way:

| Answer | What the player sees |
| --- | --- |
| `'settings'` | They open Settings in the pause menu. Your pages are tabs after the game's own. |
| `'list'` | Your entry is a row of the menu's first list, after the game's rows, and opens your pages alone. No game can do this yet: every entry is `'settings'` until one can. |
| `nil, 'hidden'` | Nothing: the entry is not for them, or four older ones are shown. |
| `nil, 'unsupported'` | Nothing: their game cannot show pages. |

Set `inSettings = true` for an entry that belongs in Settings even where a game can add a row.

A player sees at most four entries, the oldest first. Making a fifth that everyone would see
answers `false, 'limit'`.

## What the player sees

They press Esc, open Settings and go to your tab, after the game's own. Its rows look and sound as
the game's do, and Escape or the pad's back button leaves it, always. Three things to know:

- **Switches and gauges are the game's own** once the player has opened a tab of the game that has
  one. Until then a switch is a button that reads `Lock when I leave: On` and turns with each
  press, and a gauge one that reads `Horn volume: 5` and goes up by one, from 10 to 0. Your script
  hears the same either way.
- **A greyed switch or gauge** is always shown as such a button, greyed.
- **A page opened from a `page` row** takes the tab's place, with its title over the first rows and
  a last row that leads back. The tab keeps its name.

A page you change while a player looks at it follows with the next thing they do in the menu.

## The rows

| `kind` | What it is | What you hear |
| --- | --- | --- |
| `'action'` | A button. | [`PausePage.OnSelected`](ref:hook/PausePage.OnSelected) |
| `'text'` | A line that cannot be pressed. | |
| `'toggle'` | A switch. `value` is a boolean. | [`PausePage.OnChanged`](ref:hook/PausePage.OnChanged) |
| `'slider'` | A gauge. `value` is 0 to 10. | [`PausePage.OnChanged`](ref:hook/PausePage.OnChanged) |
| `'choice'` | One of 2 to 16 texts (`choices`), shown as `Colour: Red`. Each press takes the next one, and the first follows the last. `value` is its number, 1 the first. | [`PausePage.OnChanged`](ref:hook/PausePage.OnChanged) |
| `'page'` | A button that opens another page (`page`) in the same tab. That page gets a last row that leads back (`backLabel`, `'Back'`). | [`PausePage.OnOpened`](ref:hook/PausePage.OnOpened) of the other page |

Every row has an `id` (unique in the page) and a `label`, and may have a `description` (the help
line while it is highlighted), `disabled` (greyed), `hidden` and `data` (anything you want back in
the hooks). A game is sent only what a row shows: never the id or the data.

Text is plain: `~`, `<`, `>`, `{` and `}` are shown as spaces, so a label cannot carry colours or
buttons of the game's.

There is no row to type into, on purpose. A page in the game's own menu looks like the game, and
must never be able to ask a player for a password.

## Values belong to the player

A switch, a gauge and a choice have a value for each player, which the server keeps while they are
connected. The row's `value` is what a player starts with.

| Call | Meaning |
| --- | --- |
| [`page:GetValue(id, player)`](ref:method/PausePage:GetValue) | What this player has it set to. |
| [`page:SetValue(id, value, player)`](ref:method/PausePage:SetValue) | Sets it for this player: when they join, for example, from what you saved. |
| [`page:SetValue(id, value)`](ref:method/PausePage:SetValue) | Sets it for everyone, and what players start with. |

```lua
local page = PausePage.Create({
    title = 'Garage',
    sections = { { rows = { { id = 'lock', kind = 'toggle', label = 'Lock when I leave', value = true } } } },
})
PauseEntry.Create({ label = 'Garage', pages = { page } })

Player.OnJoining(function(player)
    local lock = player:GetData('garage.lock')
    if lock ~= nil then page:SetValue('lock', lock, player) end
end)
```

## Changing a page

For everyone: [`SetTitle`](ref:method/PausePage:SetTitle),
[`SetDescription`](ref:method/PausePage:SetDescription),
[`SetRow(id, changes)`](ref:method/PausePage:SetRow),
[`AddRow(section, row, position?)`](ref:method/PausePage:AddRow),
[`RemoveRow(id)`](ref:method/PausePage:RemoveRow),
[`MoveRow(id, position, section?)`](ref:method/PausePage:MoveRow) and
[`SetSections(sections)`](ref:method/PausePage:SetSections).

For one player: [`SetRowFor(player, id, changes)`](ref:method/PausePage:SetRowFor). Their own label,
their own greyed row, a row only they see (make it `hidden` and show it to them). `nil` takes their
changes away.

```lua
local page = PausePage.Create({
    title = 'Garage',
    sections = { { rows = { { id = 'bring', kind = 'action', label = 'Bring my car' } } } },
})
PauseEntry.Create({ label = 'Garage', pages = { page } })

Player.OnMoneyChanged(function(player)
    page:SetRowFor(player, 'bring', { disabled = player:GetCash() < 50 })
end)
```

A page a player has open follows, at most four times a second however often you change it. A press
the player made on the version before is ignored.

## Opening a page yourself

[`page:Open(player)`](ref:method/PausePage:Open) opens the pause menu on the page. It answers `true`,
or `false` and:

| Reason | Why |
| --- | --- |
| `'gone'` | The page was deleted, or the player left. |
| `'not-spawned'` | They are not in the world yet. |
| `'not-shown'` | No entry they see has this page. |
| `'limit'` | A script opened one for them less than three seconds ago, or they backed out of one a script opened less than ten seconds ago. |
| `'unsupported'` | Their game cannot open its menu from a script. |

[`page:Close(player?)`](ref:method/PausePage:Close) closes it for one player or for everyone.
[`PausePage.OnOpened(page, player)`](ref:hook/PausePage.OnOpened) and
[`PausePage.OnClosed(page, player, reason)`](ref:hook/PausePage.OnClosed) tell you when a page came
and went: `'back'`, `'script'`, `'deleted'`, `'left'` or `'busy'` (another screen of the game).

## The game's own entries

[`PauseMenu.SetGameEntry(name, { hidden, label })`](ref:function/PauseMenu.SetGameEntry) hides or
renames an entry of the game for everyone on your server:

```lua
PauseMenu.SetGameEntry('store', { label = 'Shop' })
```

Only entries a player can do without can be changed: now that is `'store'`
([`PauseMenu.GetGameEntries()`](ref:function/PauseMenu.GetGameEntries) lists them). When your
resource stops, or a player leaves, the entry is the game's own again. No game can hide an entry
yet: with `hidden = true` it stays, with your `label` if you gave one.
[`PauseMenu.GetSupport(player)`](ref:function/PauseMenu.GetSupport) says whether their game
can do it.

On every server the menu's **Game** entry (save, load, new game, exit game) is not there. That is
ROME VI's own doing: there is nothing to set, and a script cannot bring it back.

## What a server can never do

- Take a player's menu away. Escape and back are always the game's, and Settings, the map and
  everything that resumes stay as they are.
- Hold a player in the menu: see the limits on `page:Open`.
- Pass for ROME VI: an entry's label cannot start with that name (`false, 'invalid'`), and your
  pages come after the game's own.
- Trust the game: it only says "row 2 of the page you sent me was pressed". The server checks that
  the player has that page, that the row is there and not greyed, and that a value is one the row
  can have, before your hook runs. Past ten reports a second the rest are dropped.

## Limits

| What | How many |
| --- | --- |
| Pages of the server, and of one resource | 64 and 16; the owner changes them with [`pause_page_limit`](ref:setting/pause_page_limit) and [`pause_page_resource_limit`](ref:setting/pause_page_resource_limit) |
| Entries a player sees | 4 |
| Pages of an entry | 6 |
| Sections of a page, rows of a page | 8 and 64 |
| A label of a row, its description | 60 and 200 bytes |
| A title, an entry's label, a choice | 40 bytes |

Pages and entries belong to the resource that made them and go when it stops. A player who has one
open then sees one line, "This page is no longer available.", and goes back.
