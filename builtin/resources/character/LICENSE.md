# The character screen's licence

This resource, `character`, is free software: you can redistribute it and/or modify it under the
terms of the GNU Lesser General Public License as published by the Free Software Foundation,
either version 3 of the License, or (at your option) any later version. It is distributed in
the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See `LGPL-3.0.txt` (the GNU Lesser General
Public License) and `GPL-3.0.txt` (the GNU General Public License it builds on), both in this
folder.

## Where it comes from

It is XEL's character creator, `resources/xel_character/` of XEL
(https://github.com/xel-framework/xel), by Xeltax, at commit
`2d36c50f04862a5b0ca751629302409180a04c50`, under the LGPL-3.0-or-later. ROME VI adapted it in
December 2026:

- the scripts are Lua 5.4 on ROME VI's script API: the server makes the people
  (`Player:SetSkin`, `Player:PreviewSkin`) and holds a new player's spawn while they choose
  (`Player:SetSpawnHold`); the game shows the person and the camera (`server.lua`);
- `looks.lua`, `pieces.lua` and `sheets.lua` hold XEL's data with hashes as integers and named
  fields instead of positions; the pieces are listed in a fixed order;
- the page (`ui/`) talks to the server with `Nui.call` and `Nui.onMessage`, and has a choice of
  body;
- the words are in English (XEL's French words are kept in `config.lua`).

Every file says where it comes from in its first lines.

The keys of the two body models in `looks.lua` come from Kerosene
(https://github.com/ACDevkit/Kerosene, MIT), as XEL's README says.

## Every style: `every_style/`

`every_style/styles.lua` is under the GNU General Public License, version 3 only (`GPL-3.0.txt`),
not the LGPL and not any later version, as ExtendedShops is: it is made from the tables of the game's styles
of ExtendedShops (https://github.com/iMex6K/ExtendedShops), Copyright (c) 2026 iMex6K, under the
GNU General Public License version 3, at commit `1e21ca9efa3f4d2d4f735d3865d6b13d6c5b1aa4`:
which styles of the game there are, which part each belongs to, which are copies of one another
and which body each was made for. ROME VI sorted them into the screen's parts in December 2026.
The other files read it as data. A copy of the resource you distribute with that file carries it
under the GPL.

## The pictures

`ui/sheets/` holds pictures of the game's own characters wearing the pieces, made by XEL's
author with a script from the game. They show what each choice looks like.

## The font

`ui/fonts/` holds Barlow Condensed (https://github.com/jpt/barlow), Copyright 2017 The Barlow
Project Authors, under the SIL Open Font License 1.1: `ui/fonts/barlow-condensed-OFL.txt`.

## In ROME VI

The ROME VI server program carries this resource built in, and starts it unless the owner sets
`set character_creator off`. `romevi-server export-resource character` writes it into the
resources folder, where a copy of the same name replaces the built-in one. Changes to a copy you
distribute stay under the LGPL-3.0-or-later.
