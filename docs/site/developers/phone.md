---
title: The phone
description: Put entries in the apps of the game's own phone, make apps of your own with a page or a list, and hear what players do in them.
audience: developers
order: 32
section: The shared world
---

# The phone

Every player's phone is `player.Phone`. A resource puts things in it: apps of its own on the home
screen, pictures, the server's contacts, calls, messages and news, and it decides which stock apps
show. The player's game shows them in the game's own phone and reports what the player does; the
server checks each report against what it sent before a hook runs. Nothing runs in the game but
the framework: a resource is one program on the server.

```lua
Player.OnSpawned(function(player)
    local app = player.Phone:AddApp({ label = 'Bank', icon = 'payments' })
    if app then
        app:ShowRows({ title = 'Bank', rows = { 'Balance', 'Send money' } })
    end
end)

Phone.OnRowSelected(function(player, app, row)
    if row == 1 then
        player:Notify('Your balance: $' .. player:GetBank())
    end
end)
```

## Entries in the phone's apps

An **entry** is one thing in an app: a contact, a conversation, an article, a bill.
[`phone:GetStockApp(app)`](ref:method/PlayerPhone:GetStockApp) gives one of the phone's own apps, and
[`app:AddEntry`](ref:method/PhoneStockApp:AddEntry) puts an entry in it:

```lua
Player.OnSpawned(function(player)
    player.Phone:GetStockApp('contacts'):AddEntry({
        id = 'mechanic',
        label = 'Mechanic',
        number = '555-0100',
        data = { garage = 2 },
        onCall = function(who, app, entry)
            who.Phone.Call:Start({ name = entry.label, status = 'Calling' })
        end,
    })
end)
```

`messages`, `contacts`, `news`, `photos`, `payments`, `taxi`, `vehicles`, `realestate`, `weather`
and `fitness` take entries. With the first one, a list of the server's stands in the app's place,
under the app's own icon and in the look of the phone; when the last one goes, the app is as it was.
The camera, the videos, the Gallery and the settings take none. The game's own content (its photos,
its weather) is not in the list.

| Function | What it does |
| --- | --- |
| [`AddEntry(entry)`](ref:method/PhoneApp:AddEntry) | Adds one and returns its `id`; `nil, 'exists'` when the app has one with that `id`. |
| [`SetEntry(id, changes)`](ref:method/PhoneApp:SetEntry) | Changes the fields you give; `false` takes a field away. |
| [`RemoveEntry(id)`](ref:method/PhoneApp:RemoveEntry), [`ClearEntries()`](ref:method/PhoneApp:ClearEntries) | Takes one out, or all of this resource's. |
| [`GetEntry(id)`](ref:method/PhoneApp:GetEntry), [`GetEntries()`](ref:method/PhoneApp:GetEntries) | What you gave, `data` and all. |
| [`AddMessage(id, message)`](ref:method/PhoneApp:AddMessage) | One more message in an entry's conversation. |

What an entry shows and does is in its table. These are the fields used most; the reference has
[all of them](ref:method/PhoneApp:AddEntry):

| Field | What it is |
| --- | --- |
| `label`, `text`, `note`, `picture`, `unread` | Its row: the name, a line under it, a word at the right, a picture, the dot. |
| `body`, `messages`, `options` | What it opens to: words, a conversation, choices. An entry without any of them (or `canWrite`, `canDelete`) opens nothing: it is only chosen. |
| `button` | A button on the row: `onButton`. |
| `canWrite`, `canDelete` | A line to write in, and a Delete row: `onWritten`, `onDelete`. |
| `data` | Anything of yours. It stays on the server; the player's game never gets it. |
| `canInteract` | `canInteract(player, app, entry)`: whether the player sees it. Asked when the app opens, when the entry changes, when the player chooses it, and at `app:Refresh()`. |
| `action` | `action(player, app, entry)`: the player chose it. |

An option is a table of `id`, `label`, `description`, `data`, `enabled`, `canInteract` and `action`;
its functions get the option as a fourth argument.

**What a player does is a wish.** A call, a text, a deletion only runs your function: nothing is
sent, added or removed until your script does it. So a conversation that answers looks like this:

```lua
Player.OnSpawned(function(player)
    player.Phone:GetStockApp('messages'):AddEntry({
        id = 'office',
        label = 'Office',
        canWrite = true,
        onWritten = function(who, app, entry, text)
            app:AddMessage(entry.id, { text = text, mine = true })
            app:AddMessage(entry.id, 'Thanks. We will look at it.')
        end,
    })
end)
```

The same is heard for every entry of the resource by hooks, after the entry's own function:
[`Phone.OnEntryPicked`](ref:hook/Phone.OnEntryPicked),
[`Phone.OnOptionPicked`](ref:hook/Phone.OnOptionPicked),
[`Phone.OnEntryButton`](ref:hook/Phone.OnEntryButton), [`Phone.OnCalled`](ref:hook/Phone.OnCalled),
[`Phone.OnWritten`](ref:hook/Phone.OnWritten) and
[`Phone.OnEntryDelete`](ref:hook/Phone.OnEntryDelete). An app that opens is
[`Phone.OnAppOpened`](ref:hook/Phone.OnAppOpened).

Several resources can fill one app: the player sees one list, by `order`, and each resource changes
and hears only its own entries. They go when the resource stops.

### Limits

A resource has at most 100 entries in one app of a player and 300 on their phone. An entry has up to
12 options and keeps its last 50 messages. A list shows 38 entries at a time, with a row that turns
to the next ones. A player writes up to 500 bytes at once.

### After a restart

The server keeps nothing of a phone when it restarts, when the resource stops or when the player
leaves. Save what should last and add it again when the player spawns, as with
[`Storage`](storage.md):

```lua
local function load(player)
    return player.Account and Storage.Get('contacts:' .. player.Account) or {}
end

Player.OnSpawned(function(player)
    local contacts = player.Phone:GetStockApp('contacts')
    for _, saved in ipairs(load(player)) do
        contacts:AddEntry({ id = saved.id, label = saved.name })
    end
end)
```

A player spawns more than once: an `id` keeps an entry from being added twice.

## Apps of your own

[`phone:AddApp`](ref:method/PlayerPhone:AddApp) puts an app on this player's phone, among the game's
own: a `label`, an `icon` (a stock app's, a picture's name, or a PNG file of the resource such as
`'pictures/icon.png'`), a `badge` (a dot, or a number), an `order`, and an `id` that
[`phone:FindApp`](ref:method/PlayerPhone:FindApp) finds it by. Only the players you give it to have
it.

An app most players get is made once with [`Phone.DefineApp`](ref:function/Phone.DefineApp), then
given and taken:

```lua
local Jobs = Phone.DefineApp({
    id = 'jobs',
    label = 'Jobs',
    icon = 'taxi',
    list = { title = 'Jobs near you', tabs = { 'Driving', 'Repairs' } },
    entries = {
        { id = 'delivery', label = 'Delivery', note = '$200', tab = 1 },
        { id = 'fence', label = 'Fence', note = '$150', tab = 2 },
    },
})

Player.OnSpawned(function(player)
    if not player.Phone:FindApp(Jobs) then player.Phone:AddApp(Jobs) end
end)

Phone.OnEntryPicked(function(player, app, entry)
    if app == player.Phone:FindApp(Jobs) then
        player:Notify(entry.label .. ' is yours.')
        player.Phone:RemoveApp(Jobs)
    end
end)
```

[`app:Open()`](ref:method/PhoneApp:Open) opens it for the player, or as soon as they take the phone out (it
does not come out by itself), and [`app:Close()`](ref:method/PhoneApp:Close) closes it.

### A list, without a page

`list = true`, or a table with a `title`, up to 5 `tabs`, an `input` (a line to write in:
`Phone.OnWritten` hears it, without an entry) and the words of an `empty` list. It holds entries, with
the functions above, in the look of the phone's own apps.

### A page

`page` is one of the resource's [`dui_pages`](ref:manifest/dui_pages): HTML, CSS and JavaScript on the
phone's screen, 512 by 1024 pixels, or 1024 by 512 with `sideways = true` for an app to read with the
phone turned.

```toml
# manifest.toml
scripts = ["server.lua"]
dui_pages = ["ui/notes.html"]
files = ["ui/notes.html", "pictures/notes.png"]
```

```lua
-- server.lua
Player.OnSpawned(function(player)
    player.Phone:AddApp({ id = 'notes', label = 'Notes', icon = 'pictures/notes.png', page = 'ui/notes.html' })
end)

Nui.OnCallback('notes', function(player)
    return { 'Buy water' }
end)
```

It is a page like any other (see [Pages](pages.md)): `Nui.call` asks the server,
[`app:Send(data)`](ref:method/PhoneApp:Send) reaches `Nui.onMessage`, and it reaches sites on the web
only when the player allowed it. It runs from the moment the player opens the app until they leave
it, so what should last belongs on the server.

- **The phone's buttons** reach the page as key presses: the arrows, Enter and Escape. What the page
  does not handle is done for it: the arrows move from one button, link or field to the next, accept
  clicks it, back leaves a field, then the app. A page made of plain buttons and fields needs
  nothing more; give `:focus` a look the player can see.
- **Text**: a field that has the focus gets the keyboard by itself, and gives it back when it loses
  the focus.
- **The mouse**: `cursor = true`, [`app:SetFocus(true, true)`](ref:method/PhoneApp:SetFocus) or
  `Nui.phone.setFocus(true, true)` in the page.
- **Back always works.** A page may use back for itself (`event.preventDefault()` on Escape), but a
  second press before it answered, or back held for a moment, goes home whatever the page does. So
  does a page that stops answering, and putting the phone away.
- `Nui.phone.home()` leaves the app.

The package's example resources include both kinds as `phone-apps`.

The phone's home screen has room for 16 tiles, the game's own included. A tile that finds no room is
left out, and the player's log says so.

### One of the game's screens

An app with neither a page nor a list opens one of the game's own screens with the resource's words:

| Method | What the app opens |
| --- | --- |
| [`app:ShowRows(screen)`](ref:method/PhoneApp:ShowRows) | The game's list screen: a title, a line under it, two rows, a third under a section's title, and a list page of up to 11 rows that the second row opens. |
| [`app:ShowGallery(albums)`](ref:method/PhoneApp:ShowGallery) | The game's gallery: up to 3 albums of up to 19 of the resource's pictures. |
| [`app:ShowNothing()`](ref:method/PhoneApp:ShowNothing) | Nothing: [`Phone.OnAppOpened`](ref:hook/Phone.OnAppOpened) hears the tile and the resource answers, with a page or a menu. |

When the player has the app open, a new screen shows at once, so an app can go from one view to
the next by answering [`Phone.OnRowSelected`](ref:hook/Phone.OnRowSelected) with another
`ShowRows`. A phone has room for 12 apps, every resource's and the server's filled parts together
(an empty part gives its place to a resource's app). An app is its resource's: other resources do not hear its hooks, and it goes when the resource stops.

## Pictures

[`phone:SetPicture(name, png)`](ref:method/PlayerPhone:SetPicture) gives the player's game a PNG of
at most 512 pixels a side and 160 KiB, under a name an icon or an album then uses.
[`Resource.LoadFile`](ref:function/Resource.LoadFile) gives the bytes of a file that
[`files`](ref:manifest/files) in the manifest lists (`files = ["pictures/logo.png"]`, in a resource
without a page of its own):

```lua
Player.OnSpawned(function(player)
    player.Phone:SetPicture('logo', Resource.LoadFile('pictures/logo.png'))
    player.Phone:AddApp({ label = 'Shop', icon = 'logo' })
end)
```

A game keeps a picture for as long as it runs and holds 16 a connection: set each picture once and
name it again. Setting a name again with other bytes makes a new picture.

## Stock apps

[`phone:SetApp(app, mode)`](ref:method/PlayerPhone:SetApp) makes a stock app `'shown'`,
`'taken'` (its tile stays, but opening it opens nothing: `Phone.OnAppOpened` hears it, with the
app's word) or `'hidden'`; `nil` gives it back to the server's switch for it
([`phone_app_news`](ref:setting/phone_app_news) and the others: off hides the app).
[`phone:SetAppBadge`](ref:method/PlayerPhone:SetAppBadge) puts a dot on a stock tile and
[`phone:SetAppEnabled`](ref:method/PlayerPhone:SetAppEnabled) greys one out. The words are
`messages`, `vehicles`, `taxi`, `contacts`, `camera`, `payments`, `fitness`, `gallery`, `photos`,
`news`, `weather`, `realestate`, `video` and `settings`.

The stock Contacts app holds the people of the story, so it is never shown as the game has it. The
server's own Contacts stands in its place (below), or nothing with
[`phone_contacts off`](ref:setting/phone_contacts).

The game's home screen has ten of these apps on a server. Taxi, vehicles, payments and real estate
are not on it: the game shows them later in its story. The other ten all open.

### What the phone leaves out of the story

On a server the phone belongs to the player, not to Lucia or Jason:

- **Contacts, Messages and News** open the server's own app. Without content each says so ("No
  contacts yet", "No messages yet", "No news yet"). `phone:SetApp('messages', 'shown')` gives a
  player the game's own Messages again, and the same goes for `'news'`.
- **The Gallery** has one album, My Photos, with the pictures the player took. The story's albums
  are gone.
- **Settings** offers the wallpapers that show colors, patterns and landscapes, none of a
  character. A home screen that had one of those shows the first of the others.
- **Settings and Fitness** show the player's own name and character at their top (below).

This needs no setting. It holds on servers only: in the story the phone is as it was, and nothing
of the player's photos, saves or story settings is changed. A game older than this keeps the
story's pictures, wallpapers and names, but has the three apps of the first line.

## Whose phone it is

At the top of Settings and Fitness the phone shows its owner: the player's name on the server, and a
portrait of their character as it looks now, which the player's own game makes. After a change of
clothes or face the portrait follows once the look has stayed the same for a few seconds, or at once
if their game made one of that look on your server before. Until there is one, and when none can be
made, the phone shows a neutral picture. A phone that is open changes at once.

**To show the character's name** instead of the player's, use
[`phone:SetOwner`](ref:method/PlayerPhone:SetOwner). It sets another name, picture or both, and without an
argument takes them back. The server keeps it while the player is there and your resource runs, not for each
character: call it again when the player switches to another one, as [the character
switcher](character-switcher.md#choosing) shows.

```lua
Player.OnSpawned(function(player)
    player.Phone:SetOwner({ name = 'Sam Reyes' })
end)
```

These two apps are where the phone shows its owner. Other places with a face show somebody else: the
person a conversation is with, or the account whose pictures are looked at.

## The server's Contacts, calls, Messages, News and Gallery

The parts below stand in a stock app's place on the home screen. Contacts, Messages and News are
there from the start and say that they are empty until a resource fills them; the Gallery is the
game's own until then. They are shown on the game's own list screen (the Gallery on its gallery
screen), a page of 11 rows at a time with `More` to turn the page. They are lists of words; for
pictures, conversations with typing, buttons and data of your own, use entries (above). Both can be
used at once: what these parts hold then stands in the same list as the entries, with its own hooks.

| Part | What the resource gives | What it hears |
| --- | --- | --- |
| [`player.Phone.Contacts`](ref:class/PhoneContacts) | Up to 64 contacts, each with actions: `'call'`, `'message'` or its own | [`Phone.OnContactSelected`](ref:hook/Phone.OnContactSelected), [`Phone.OnContactAction`](ref:hook/Phone.OnContactAction) |
| [`player.Phone.Call`](ref:class/PhoneCalls) | A call made (`Start`) or coming in (`Ring`), shown in Contacts with `Hang up`, or `Answer` and `Decline` | [`Phone.OnCallAnswered`](ref:hook/Phone.OnCallAnswered), [`Phone.OnCallEnded`](ref:hook/Phone.OnCallEnded) |
| [`player.Phone.Messages`](ref:class/PhoneMessages) | Up to 16 threads, their last 32 messages and the replies the player may choose | [`Phone.OnThreadOpened`](ref:hook/Phone.OnThreadOpened), [`Phone.OnMessageReply`](ref:hook/Phone.OnMessageReply) |
| [`player.Phone.News`](ref:class/PhoneNews) | Up to 32 articles | [`Phone.OnNewsOpened`](ref:hook/Phone.OnNewsOpened) |
| [`player.Phone.Gallery`](ref:class/PhoneGallery) | Up to 3 albums of the resource's pictures | [`Phone.OnGalleryPictureSelected`](ref:hook/Phone.OnGalleryPictureSelected) |
| [`player.Phone.Camera`](ref:class/PhoneCamera) | Whether the camera's tile is greyed out | |

```lua
Player.OnSpawned(function(player)
    player.Phone.Contacts:Set({ { id = 'mechanic', name = 'Mechanic', actions = { 'call' } } })
end)

Phone.OnContactAction(function(player, id, action)
    if action == 'call' then
        player.Phone.Call:Start({ name = 'Mechanic', status = 'Calling' })
    end
end)
```

A call is what the screen shows: the voice between two players is the voice chat's, which the
resource connects when the call is answered. The phone does not open by itself for a call coming
in: the tile gets a dot, and the player opens Contacts to answer.

## How the player holds the phone

[`phone:GetState()`](ref:method/PlayerPhone:GetState) says how the player holds their phone:
`'away'`, `'home'` (out, on the home screen or in an app), `'camera'`, `'calling'`, `'call'` or
`'closing'`. [`Phone.OnOpened`](ref:hook/Phone.OnOpened), [`Phone.OnClosed`](ref:hook/Phone.OnClosed)
and [`Phone.OnStateChanged`](ref:hook/Phone.OnStateChanged) hear the changes. Other players see a
phone in the player's hand when they are on foot.

## Which phone the player holds

The game has five phones and gives the player one of them, often another each time it comes out.
[`phone:SetModel(model)`](ref:method/PlayerPhone:SetModel) keeps one for the player: their game
always gives them that phone, and every other player sees the same one in their hand.
[`Phone.GetModels()`](ref:function/Phone.GetModels) lists the five by their model keys (in this
order they look blue-grey, black with a home button, all screen with a camera hole, black and
silver, and long and thin); a key that is not one of them raises. `nil` lets the game pick again.

```lua
local SILVER = Phone.GetModels()[4]

Player.OnSpawned(function(player)
    player.Phone:SetModel(SILVER)
end)
```

The server keeps the phone while the player is here, and gives it to every game, those that join
later too. [`phone:GetModel()`](ref:method/PlayerPhone:GetModel) says which one it keeps. When the
resource that set it stops, the player's phone goes back to the game's pick; a resource that sets
another replaces it.

## A page on the phone's screen

A resource can show one of its pages on the phone's own screen in place of the game's: an
in-game function makes a page in the world of 512 by 1024 pixels and puts it on the phone with
`dui:SetOnPhone(true)`. While it is there, the phone under it opens none of its apps, and the
in-game function passes the phone's keys on to the page. The page can keep one stock app ready
under it, such as the camera, that the player's next Enter opens once the page lets it
(`dui:SetPhoneApp`, `dui:OpenPhoneApp`). The section "On the phone's screen" of
[Pages in the world](world-pages.md) shows how.

## When the phone cannot

[`phone:CanAddApps()`](ref:method/PlayerPhone:CanAddApps) says whether a player's phone takes a
resource's apps: `false, 'off'` while the `phone` game system is off for them (see
[Game systems per player and bucket](game-systems.md)), `false, 'unsupported'` when their game's build does
not have what the phone needs. Then the phone is the game's own, and the methods answer the same
words. What a resource asked for stays, and shows again when the phone is on.

**A player with an older ROME VI** has the same apps with less in them. Entries and list apps are
shown on the game's own list screen: names, notes and options, without pictures, buttons, tabs and
writing. An app with a page says "This app needs a newer ROME VI", and `app:Open`, `app:Close`,
`app:Send` and `app:SetFocus` answer `false, 'unsupported'`. The owner's name and picture are not
shown.

Every report from a game names only ids the server gave that player; any other is dropped, and a
game sends at most 20 a second.
