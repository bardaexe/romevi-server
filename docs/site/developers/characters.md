---
title: Characters and clothing
description: How GTA VI makes a person (a model and wardrobe pieces), players' skins kept by each server for each account, finding pieces in the catalog, listing what a model can wear for a clothing menu, how tall a person stands, tattoos, hair and make-up, the natives for appearance, the spawn hold and the preview person.
audience: developers
order: 17
section: The shared world
---

# Characters and clothing

A player can be a person of their own instead of the game's story character: a body, a face,
hair, clothes and tattoos. The server decides who each player is, and their game makes that
person; every other player sees the same person. That person is a **skin**. The server carries
no character screen of its own: your resources give players their skins.

## How the game makes a person

In GTA VI a person is a **model** wearing **pieces**: the items of that model's wardrobe. Every
part of a person is a piece of a category:

- the face: a head, eyes, teeth, eye caps and the skin of the body, with an upper and a lower
  body;
- hair and its colour, beards and moustaches and their colours, eyebrows and their colour;
- make-up: lipstick, eyeliner, eyeshadow, blush;
- piercings, grills, fingernails and toenails;
- tattoos, one category a body zone;
- the clothes: tops, trousers, shoes, hats, glasses, watches and jewellery, about fifty
  categories. A hat or a watch is a piece like a shirt.

A piece is a 32-bit hash: the hash of its lowercase name (`Hash.Of(name)`), the number a skin
takes. There are no drawable or texture numbers, no sliders and no colour values. A shop
garment in another colour is another piece, a hair colour is a piece worn beside the hair, and
another face is another head piece. The pieces of the city's people's wardrobes may also have
colour keys: the same piece in another colour, which a skin carries in `variants` (see
[Colours](#colours)).

## Skins

| Method | Returns | What it does |
| --- | --- | --- |
| [`player:SetSkin(skin)`](ref:method/Player:SetSkin) | `Promise` | Makes them this person, in their game and for everyone; this server keeps it for their account. |
| [`player:GetSkin()`](ref:method/Player:GetSkin) | `Skin?` | The skin they have, or nil for the game's own character. |
| [`player:ClearSkin()`](ref:method/Player:ClearSkin) | `Promise` | Back to the game's own character; the kept skin is removed. |
| [`player:PreviewSkin(skin?, position?, heading?)`](ref:method/Player:PreviewSkin) | `Promise` | Shows a person only they see, standing still. Nil removes it. |
| [`player:SetSpawnHold(held)`](ref:method/Player:SetSpawnHold) | `boolean` | Holds their spawn while your resource needs it. |

A skin is a model and up to 64 pieces of the model's own wardrobe, as their hashes or names,
the colour keys of the pieces worn in another colour than their normal one, and how tall the
person stands ([Height and build](#height-and-build)): see the shape
[`Skin`](ref:shape/Skin). The promises resolve with a
[`SkinResult`](ref:shape/SkinResult) once their game made the person: `made`, and `missing`, the
pieces the game refused (the person is made without those) and the pieces it put on in their
normal colour because it has not the colour the skin asked for. `reason` is
[`'unsupported'`](ref:reason/unsupported) when the person was made but their game could not give
the skin's height. They reject with
[`'gone'`](ref:reason/gone) when the player leaves first and with
[`'timeout'`](ref:reason/timeout) when their game does not answer within 60 seconds.

```lua
local SUIT = {
    model = 0xF696E2E66386F821,
    pieces = { 0xE90B86E6, 0x9656D27C, 0x9BB292B4, 0xBF43D9DD, 0x50D6B36C, 0xC9161533, 0xC3DD28E1 },
}

Command.Register('suit', function(player)
    if not player then return end
    player:SetSkin(SUIT):Then(function(result)
        if result.made then
            player:Notify('Suited up')
        end
        if #result.missing > 0 then
            print(('%s: %d pieces refused'):format(player.Name, #result.missing))
        end
    end, function(reason)
        print('no suit: ' .. reason)
    end)
end, { help = 'Puts on the suit' })
```

What to know:

- A skin's pieces belong to its model: a head of one body does not go on the other. A piece the
  model does not have is refused and listed in `missing`; the rest is made.
- Styles (hair, beards, eyebrows, make-up, tattoos, piercings, grills, nails) of the other body
  and of the city's people go on any model: see [Every style on every body](#every-style-on-every-body).
- A skin with only a model and no pieces is the model as the game makes it.
- A skin of the same model and height that only puts pieces on, or takes clothes and accessories
  off, changes on the player as they stand, with no wait: a mask, a hat or a jacket goes on or
  off at once. Any other change (another model, a height, a tattoo, hair, make-up or a body piece
  taken off) makes their person again, and two of those are at least 8 seconds apart in their
  game. A newer skin replaces one not made yet: the older promise resolves with `made = false`,
  and one that waits for a change on the player goes next.
- A change on the player that the game does not take is made the other way, as a new person.

A mask on and off again, by a command: the same model and height, so it changes at once.

```lua
Command.Register('mask', function(player)
    if not player then return end
    local skin = player:GetSkin()
    if not skin then return end
    local masks = {}
    for _, piece in ipairs(Wardrobe.GetPieces(skin.model, 'masks')) do
        masks[piece] = true
    end
    local pieces, wore = {}, false
    for _, piece in ipairs(skin.pieces or {}) do
        if masks[piece] then
            wore = true
            if skin.variants then skin.variants[piece] = nil end
        else
            pieces[#pieces + 1] = piece
        end
    end
    local first = Wardrobe.GetPieces(skin.model, 'masks')[1]
    if not wore and first then
        pieces[#pieces + 1] = first
    end
    skin.pieces = pieces
    player:SetSkin(skin)
end, { help = 'Puts a mask on, or takes it off' })
```
- A skin raises an error at once when it is no skin: no model, more than 64 pieces, a piece 0 or
  the same piece twice, or a height the game does not have.
- The server keeps the skin a player was made in its own database, under their portal account,
  and makes it again at their next join before they spawn. Skins belong to the server: another
  server never sees this one's, and the portal keeps none. A player without a portal account
  keeps their skin for this visit only.
- The console's [`skin_clear`](ref:command/skin_clear) removes kept skins, for one player on the
  server or all. The players affected are the game's own character at their next join.
- A player without a skin is the game's own character. The server gives nobody a skin by
  itself: a resource calls `SetSkin`.

## Finding pieces

The [catalog](/catalog/peds) lists them, by name and hash, with a copy button:

- **[Peds](/catalog/peds)**: every ped model, with its wardrobe: the outfits it comes in and
  every piece it can wear, by category.
- **[Clothing](/catalog/clothing)**: every garment, costume piece, piercing, grill and nail.
- **[Hair, make-up and tattoos](/catalog/styles)**: every hairstyle, hair colour, beard,
  moustache and their colours, eyebrows and their colours, make-up and tattoo, by class and, for
  tattoos, by body zone.

A whole person is a face and clothes. For a street body, the face is six pieces that go together: a
head with the eyes, teeth and eye caps made for it, and the upper and lower body that go with it; then a skin piece (the tone of the whole body), and the clothes. Without a top,
trousers and shoes, a person stands in what the model wears under them; a skin with only a hat
is a person with only a hat.

The two street bodies these pages use are the models `0xF696E2E66386F821` (a man) and
`0xF78BB15D0A04C78B` (a woman).

## Listing what a person can wear

A clothing menu builds itself from the server: the [`Wardrobe`](ref:class/Wardrobe) group lists
what a model can wear, by category, and the outfits the game has for it. Nothing needs to be
written into your resource: the server carries a table of every ped model's wardrobe, made from
the same data as the catalog, and answers at once, the same for every player, with nobody online.

| Function | Returns | What it does |
| --- | --- | --- |
| [`Wardrobe.GetCategories(model)`](ref:function/Wardrobe.GetCategories) | `WardrobeCategory[]` | The categories a model has pieces in, with how many: the menu's rows. |
| [`Wardrobe.GetPieces(model, category, options?)`](ref:function/Wardrobe.GetPieces) | `integer[]` | The pieces of one category the model can wear: a row's choices. |
| [`Wardrobe.GetOutfits(model)`](ref:function/Wardrobe.GetOutfits) | `WardrobeOutfit[]` | The game's outfits for the model: whole skins to start from. |
| [`Wardrobe.GetVariants(model, piece)`](ref:function/Wardrobe.GetVariants) | `integer[]` | The colour keys the model can wear a piece in besides its normal one. |
| [`Wardrobe.GetCategory(piece)`](ref:function/Wardrobe.GetCategory) | `integer?` | The category of a piece, or nil for a piece the table does not have. |

A model is a name or its 64-bit key, a category a word (`'hair'`, `'tshirts'`) or its hash, a
piece a name or its hash; what comes back are numbers.

- A [`WardrobeCategory`](ref:shape/WardrobeCategory) has the category's hash (`category`), its
  word where one is known (`name`; many categories are known by their hash only), its `group`
  (`face`, `hair`, `makeup`, `tattoo`, `clothing`, `jewellery` or `other`, the order they are
  listed in), a tattoo category's body `zone`, `count` (how many pieces `GetPieces` gives),
  `own` (how many of them are the model's own), `everyBody` and `several`.
- A [`WardrobeOutfit`](ref:shape/WardrobeOutfit) has its name hash, `picked` (the game may dress
  a ped of the model in it by itself), `pieces` and, when some of them are in another colour,
  `variants`: with the model, a whole skin.
- **`everyBody`**: a category of styles (hair, facial hair, eyebrows, their colours, make-up,
  tattoos, piercings, grills, nails). For a model that is a person, its pieces list the styles
  other people wear too, after the model's own. `GetPieces(model, category, { own = true })`
  gives the model's own only. An animal lists its own pieces only.
- **`several`**: a person wears several pieces of the category at once (the tattoo zones). In
  every other category a new piece replaces the one worn.
- The order is fixed (named pieces by name, then by hash), so `pieces[index]` is the same piece
  every time, until the server is updated. "None" is a skin without a piece of the category.
- The model's own pieces always go on. A style of other people goes on when the game has it or
  can bring it in (see [Every style on every body](#every-style-on-every-body)); else it comes
  back in `missing`. The list refuses nothing: `SetSkin` and `PreviewSkin` take any piece.
- **The game keeps about 24 pieces on one person** and leaves out the rest; those come back in `missing`.
  Many of the game's own outfits have more. The server therefore puts every skin in order: the body, the
  face and hair, the clothes, then jewellery and gear, then make-up and tattoos, then everything else.
  `GetSkin` gives the pieces in that order. Pieces of one category keep the order you gave them in.
- A shop garment in another colour is another piece of the same category. Other pieces may have
  colour keys: see [Colours](#colours).
- The catalog's [peds](/catalog/peds) show the same wardrobes, with names and pictures.

```lua
local model = 0xF696E2E66386F821
local categories = Wardrobe.GetCategories(model)  -- the menu's rows, with counts
local hair = Wardrobe.GetPieces(model, 'hair')    -- #hair choices; hair[index] is the piece

-- Put piece `picked` on: it replaces the piece of the same category, except where a person
-- wears several (tattoos).
local function with(skin, picked, category)
    local pieces = {}
    for _, piece in ipairs(skin.pieces or {}) do
        if category.several or Wardrobe.GetCategory(piece) ~= category.category then
            pieces[#pieces + 1] = piece
        end
    end
    pieces[#pieces + 1] = picked
    return { model = skin.model, pieces = pieces }
end

-- A whole person to start from: the model's first outfit, in its colours.
local outfit = Wardrobe.GetOutfits(model)[1]
local start = { model = model, pieces = outfit.pieces, variants = outfit.variants }
```

A hair colour, a beard colour and an eyebrow colour are categories of their own (`haircolor`,
`beardcolor`, `browscolor`), listed like any other.

## Colours

Many pieces of the city's people's wardrobes come in several colours of the same piece: the game
keeps one piece and a colour key for each of its colours. A skin wears such a piece in another
colour than its normal one through `variants`, a table from the piece (its hash or name) to its
32-bit colour key. [`Wardrobe.GetVariants(model, piece)`](ref:function/Wardrobe.GetVariants)
lists the keys the model's wardrobe has the piece in; an empty list means only the normal colour
is known. A piece left out of `variants` is in its normal colour.

- A colour for a piece the skin does not list, or a key 0, raises at once.
- [`GetSkin`](ref:method/Player:GetSkin) gives `variants` only when there are some, keyed by the
  piece's hash. Skins kept before colours were carried read without them.
- A key the game does not have for that piece puts the piece on in its normal colour, and the
  piece comes back in `missing`.
- Everyone sees the colours, on the player and on a [preview person](#a-preview-person).
- Shop garments have no colour keys: another colour of one is another piece.

```lua
-- Wear piece `piece` of the player's skin in its next colour; after the last, the normal one.
local function nextColour(player, piece)
    local skin = player:GetSkin()
    if not skin then return end
    local colours = Wardrobe.GetVariants(skin.model, piece)
    local variants = skin.variants or {}
    local now = 0
    for index, key in ipairs(colours) do
        if key == variants[piece] then now = index end
    end
    variants[piece] = colours[now + 1]
    player:SetSkin({ model = skin.model, pieces = skin.pieces, variants = variants })
end
```

## Height and build

A skin's `height` is how tall the person stands, in centimetres. The game has a table of heights
for people, and a skin takes one of its grown-up ones: **162, 167, 172, 177, 182, 187 or 192**.
Anything else raises. Without a `height`, a person is as tall as the game makes the model: a
man of the city usually 182 cm and a woman 172.

```lua
Command.Register('height', function(player, args)
    if not player then return end
    local skin = player:GetSkin()
    if not skin then return player:Notify('Choose a skin first') end
    skin.height = math.tointeger(tonumber(args[1])) -- none: the model's own height
    local ok, why = pcall(function() return player:SetSkin(skin) end)
    if not ok then player:Notify('162 to 192, in steps of 5') end
end, { help = 'How tall you stand, in centimetres' })
```

- **It is part of the skin.** The server checks it, keeps it with the skin for the account and
  gives it to every game: whoever joins later or comes near sees the same height. A shared ped
  takes it the same way ([`ped:SetSkin`](ref:method/Ped:SetSkin)), and so does the
  [preview person](#a-preview-person).
- **The whole body grows or shrinks**: the body, its clothes, its collision and the shapes that
  shots hit, together. The range is the one the game's own grown-up people have, so walking,
  seats, cover and clothes work as they do for them.
- **Hits.** The shooter's game sees the target at the skin's height and its shots hit the body
  drawn there: a shot over a short person's head misses. The server then judges the hit as any
  other, by where the target stood, how far the weapon reaches and what covers them; it lets a hit
  be up to 2.5 metres from the target's middle, far more than the 20 cm a height can change. Damage
  does not depend on height.
- **A change of height only** is quick on other players' screens: nobody is dressed again. The
  player's own game makes their person again, as for every change of model (8 seconds apart). Taking a
  height away makes the person again everywhere, out of sight, and changes them in one frame.
- **It ends with the skin.** `ClearSkin`, leaving and switching servers bring back the game's own
  character at its own height, and nothing goes into the player's own save.
- A game that cannot give the height makes the person without it, and the result's `reason` is
  `'unsupported'`.

**Weight and muscle.** The game has no slider for them, and no way to change one part of a body. It
has body shapes for its two story characters only, and they are pieces of category `0x1E047664`:
three for the man (model `0xFBF1DAE41545B75D`) and two for the woman (`0x6B13B6B43F959856`). List one
in the skin's `pieces` like any other piece; whether it shows in every outfit is not yet confirmed
in the game. The street bodies have none.

```lua
-- The body shapes a model has: empty for the street bodies.
local BODY_SHAPE = 0x1E047664
print(#Wardrobe.GetPieces(0xFBF1DAE41545B75D, BODY_SHAPE))
```

## Tattoos

A tattoo is a piece like a shirt. Its category is its body zone: the face, the forehead, the
neck, the chest, the stomach, the back, the ribs, each arm and shoulder, each wrist, hand and
fingers, each leg and foot. A person wears tattoos of several zones at once, and several of one
zone.

- Putting one on is a new skin with it among the pieces; taking one off is a new skin without
  it. Both are kept and seen by everyone, as any skin is.
- The tattoos the city's people wear go on any model: see the next section.
- To show one without saving it, use the [preview person](#a-preview-person).

```lua
-- One tattoo more on the skin the player has: its hash from the catalog's tattoos.
local function addTattoo(player, tattoo)
    local skin = player:GetSkin()
    if not skin then return end
    local pieces = { table.unpack(skin.pieces or {}) }
    pieces[#pieces + 1] = tattoo
    player:SetSkin({ model = skin.model, pieces = pieces })
end
```

## Hair, beards, eyebrows and make-up

The same: each is a piece of its category, and its colour is another piece of the colour's
category (`haircolor` beside `hair`, `beardcolor` beside a beard, `browscolor` beside the
eyebrows). A haircut and its colour are two pieces of one skin. Make-up has one category each
for lipstick, eyeliner, eyeshadow and blush. Piercings, grills, fingernails and toenails are in
the catalog's clothing.

## Every style on every body

The game keeps many styles only while a person of the city who wears them is around, and makes
each style's 3D model for one body. ROME VI's games handle both for every skin, whichever
resource made it:

- A piece of a skin that only people of the city wear is brought in first: the game loads one
  such person's clothes without making the person, then puts the skin on. That can take a few
  seconds the first time; a skin waits at most ten seconds for it, then is made with what is
  there, and what did not come is in `missing`.
- On the two street bodies (`0xF696E2E66386F821`, `0xF78BB15D0A04C78B`) and on the two story
  characters, a style made for the other body is fitted to the body that wears it where the game
  has the same style for both: some hairstyles, eyebrows, lashes, the grills. Others are worn as
  they are and may sit a little off.
- The game keeps one fit of a style at a time: while a person of one body wears a style fitted
  for them, a person of the other body wearing the same style at the same time sees it as made.

## Natives for appearance

GTA VI has no natives for clothes by number, head blends, face features, overlays, hair colours
or eye colours: a person is a model and pieces, and pieces go on through a skin. What the game
does have reads a person or takes a piece off. A native changes the game it runs in only: what
everyone sees, and what is kept, is the skin.

The game's own kit listing natives (`_GET_KIT_ENTRIES_FOR_MODEL`, `_GET_INCLUDED_KITS_FOR_MODEL`,
`_GET_ALL_TYPES_OF_KIT`, `_INVENTORY_GET_KIT_ITEM_DATA_AT_INDEX`) hand over arrays that only the
game's own scripts can read: they are not available to resources. [`Wardrobe`](#listing-what-a-person-can-wear) lists a model's wardrobe instead.
`_GET_KIT_TYPE(piece)` and `_IS_KIT_MANAGED(piece)` read one piece and are safe; what their
answers mean is not yet confirmed in the game.

| Native | What it does |
| --- | --- |
| [`_GET_KIT_CATEGORY(piece)`](ref:native/_GET_KIT_CATEGORY) | A piece's category hash, or 0 while the piece is not loaded in that game. |
| [`_IS_PED_WEARING_ITEM_IN_CATEGORY(ped, category)`](ref:native/_IS_PED_WEARING_ITEM_IN_CATEGORY) | Whether the ped wears a piece of that category. Not yet confirmed in the game. |
| [`_GET_ITEMSLOT_KIT_FOR_PED(ped, slot)`](ref:native/_GET_ITEMSLOT_KIT_FOR_PED) | The piece in one of the ped's slots, or 0. What the slots are is not yet known. |
| [`_REMOVE_OUTFIT_KIT_FROM_PED(ped, piece)`](ref:native/_REMOVE_OUTFIT_KIT_FROM_PED) | Takes one piece off, in that game only; the next skin puts back what it lists. Not yet confirmed in the game. |
| [`_DOES_KIT_EXIST(store, piece)`](ref:native/_DOES_KIT_EXIST) | Whether a piece is in one of the game's kit stores. |
| [`IS_PED_MALE(ped)`](ref:native/IS_PED_MALE) | Whether the ped's body is a man's. |

- `CLEAR_PED_DECORATIONS` exists, but what it clears in this game is not known: it is not the
  way to take tattoos off. A tattoo comes off with a skin without it.
- The game's outfit-collection natives (request a collection, copy a ped's outfit into it, load
  it, apply it) cannot dress a ped from a resource: loading a collection needs a wait that only
  the game's own scripts hold, and the natives that take it are refused. That is why dressing
  goes through `SetSkin` and `PreviewSkin`, which the framework does with the game's own
  functions.

## A screen before the spawn

A screen of your own before a player enters the world (a character screen, rules to accept)
holds their spawn: [`player:SetSpawnHold(true)`](ref:method/Player:SetSpawnHold). While any
resource holds a player, a spawn ordered for them waits, whichever resource ordered it, and goes
out once every resource let go. A hold goes by itself when its resource stops, when the player
leaves and when their game reconnects.

The player's game is told when their spawn is held. A joining player's game keeps its loading screen
up until their spawn is in place, except while a resource holds it: then the loading screen comes
down as soon as the game's story is ended, the kept skin is made and one of your pages has the focus
([`Nui.SetFocus`](ref:function/Nui.SetFocus)), or a camera of yours shows (`RENDER_SCRIPT_CAMS`). A
page without the focus, as a chat or a HUD, does not end it, and stays hidden under it. When neither
comes, the loading screen goes 15 seconds later all the same, so give your page the focus as you
show it. The spawn that follows once every resource let go arrives under a short black fade: the
player sees the screen go black, then stands at the spawn once the ground there is loaded, and
`Player.OnSpawned` is heard when the fade lifts.

A player who joins without a restart (from single player, or from another server) sees your page over the
city from high above, unless you show a camera of your own. Their person is out of sight and cannot move or
be hurt until you place them. When every resource let go, the camera comes down onto them at the spawn
instead of the black fade.

To say yourself when the loading screen goes, and where the camera waits meanwhile, see
[The loading screen and the sky camera](join-camera.md).

A player whose skin is kept for their account waits up to 20 seconds for their game to make it
before their spawn goes out, so nobody sees the game's own character first.

## A preview person

[`player:PreviewSkin(skin, position, heading)`](ref:method/Player:PreviewSkin) shows a person in
that player's game only, standing still at `position` and turned to `heading` (degrees). A new
preview replaces the one before; the person shown stays until its replacement is ready, so it
does not blink. Without `position`, it stands where the player stands. The preview goes when your
resource stops. It is also the way to try a piece on without saving it: show the player's skin
with the piece added, beside them.

```lua
local function showBeside(player, skin)
    local at = player:GetPosition()
    if not at then return end
    player:PreviewSkin(skin, Vector3(at.x + 1.5, at.y, at.z), 180)
end
```

### Changing the preview quickly

A menu that shows each choice on the preview person can call `PreviewSkin` after every change:

- **The same model** is changed on the person shown: only the pieces that changed come off and
  go on, which takes a moment. When a piece the person wears cannot come off on its own (hair,
  face and make-up pieces among them), or the model changes, a new person is made and dressed out
  of sight, and it replaces the one shown once it is ready. Every piece goes on one after the
  other, so a new person takes a second or two.
- **Changes do not cancel each other.** While one change is under way, newer ones wait, and only
  the newest is carried out next. The ones it replaced resolve with `made = false` and
  `replaced = true`: not a failure, so a menu can leave them out of its messages.

```lua
local function preview(player, skin, at, heading)
    player:PreviewSkin(skin, at, heading):Then(function(result)
        if not result.made and not result.replaced then
            print('the game could not show this look')
        end
    end)
end
```

The first preview of a menu needs a person made from nothing. If your menu hides the player's
own ped while they choose, hide it once that first preview resolved with `made = true`, so the
player always sees someone.

## The radar

[`_SET_SHOW_MINIMAP_OVERRIDE(value)`](ref:native/_SET_SHOW_MINIMAP_OVERRIDE) takes one switch,
which the game keeps. Whether `true` shows or hides the radar, and whether it holds or must be
set again, is not yet confirmed in the game: try both in an [in-game
function](in-game-functions.md) before you rely on it.

## A worked example

The example resource `wardrobe`, in the server package's example resources, is a clothing menu
by chat commands that names no piece and no category: everything comes from `Wardrobe`.
`/model <name>` starts a draft of a model in its first outfit, `/outfit <n>` starts again from
another of its outfits, `/categories [page]` lists the model's categories (number, name or hash,
group, count), `/next <category>` and `/prev <category>` step through a category's pieces,
`/pick <category> <index>` takes one by number, `/none <category>` none and
`/colour <category> <index>` wears the category's piece in that colour (0 its normal one), each
shown on a preview person beside the player. `/save` makes the draft their skin (a draft of
their own model and height that only adds or takes off clothes changes on them at once; any other
waits until 8 seconds have passed since their last new person), `/cancel` drops the draft and the preview, and `/plain` goes back to the game's
own character. It keeps each player's draft and the index they are at in each category, and says
which pieces came back in `missing`.
