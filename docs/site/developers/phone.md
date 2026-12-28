---
title: The phone
description: Put apps, pictures, contacts, calls, messages and news in the game's own phone from a resource, and hear what players do in it.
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

## Apps of a resource

[`phone:AddApp`](ref:method/PlayerPhone:AddApp) puts a tile on the home screen with a label, an
icon (a stock app's, such as `'camera'`, or a picture of the resource) and a dot. A tile opens one
of the game's own screens with the resource's words:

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
[`files`](ref:manifest/files) in the manifest lists (`files { 'pictures/logo.png' }`, in a resource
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
- **Settings and Fitness** show no character's name or face at their top.

This needs no setting. It holds on servers only: in the story the phone is as it was, and nothing
of the player's photos, saves or story settings is changed. A game older than this keeps the
story's pictures, wallpapers and names, but has the three apps of the first line.

## The server's Contacts, calls, Messages, News and Gallery

The parts below stand in a stock app's place on the home screen. Contacts, Messages and News are
there from the start and say that they are empty until a resource fills them; the Gallery is the
game's own until then. They are shown on the game's own list screen (the Gallery on its gallery
screen), a page of 11 rows at a time with `More` to turn the page. They are lists of words: the
stock screens of these apps, with portraits and their own look, are not used yet.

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

Every report from a game names only ids the server gave that player; any other is dropped, and a
game sends at most 20 a second.
