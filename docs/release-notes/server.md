**Before you update**
- **A server of build 14 or older has to be updated once by hand.** Download the new build, stop the server, replace the program and start it again: https://docs.romevi.net/owners/updating. Or write `automatic = true` under `[updates]` and restart it: it downloads the new build, and takes it up at the restart after that. From then on every server keeps itself up to date.
- **A resource's manifest is `manifest.toml` now.** A `manifest.lua` still works in this one release: the console warns once for each resource and shows the finished `manifest.toml` to copy. The next release no longer reads it: https://docs.romevi.net/developers/manifest
- Your settings and your resources stay as they are. Players with the game of 27 December can still join.
- `game.stamina`, `game.story_door_locks`, `updates.automatic` and `directory_endpoint` are no settings any more. A line that still names one counts for nothing: the server starts, and the log says which line you can delete.
- **Explosions now do the damage of their real type, so rockets hit much harder.** If a script names an explosion's type by its number, check it: a rocket is 38, a car 5, a molotov 2 and tear gas 14. The list: https://docs.romevi.net/developers/explosions-and-fire
- What a player's own game has to do, such as a page with the mouse alone, a screenshot from a place or a camera above the map, needs a player whose ROME VI is up to date too.

**New**
- Server mods: choose mods in `mods.toml`, and every player on your server has exactly those. Players see all of them before they join, and allow all of them or do not join. A mod that is a program is marked as a risk. Players need the new launcher or the new mod to join a server that has mods: https://docs.romevi.net/owners/mods
- At each start the server names the mods that have a newer version, with the line to write. No mod changes by itself.
- The server looks for a newer build each time it starts, and installs it by itself. A running server gets a new version only after a restart. A new build that does not start is taken back by itself: https://docs.romevi.net/owners/updating
- `server_list` under `[network]` names the server list your server reports to: the portal's, one of your own, or none: https://docs.romevi.net/owners/server-toml
- Resources can give players vehicles of their own, which the server keeps over restarts: add, call, deliver, put away and remove them, and say who may enter. The example `garage` shows it with `/givecar`, `/cars`, `/callcar` and `/storecar`: https://docs.romevi.net/developers/personal-vehicles
- An interaction can have several options, each with its own button, its own action and its own check of who may use it. Options can be greyed out with the reason, and added, changed and removed at any time: https://docs.romevi.net/developers/interactions-and-menus
- Interactions can be put on every vehicle, person, object or player, and everywhere in an area.
- Resources can keep a player's loading screen up and set its text, and hold the player's camera above the map, move it and bring it down: https://docs.romevi.net/developers/join-camera
- Resources can give a player as many characters of their own as they like, on the key the story uses to switch, each with a portrait. A resource can turn on names, a line under them and a count, and say how many portraits there are at once. A new portrait takes about ten seconds, and now and then one is missing or incomplete: a resource can give a picture of its own instead. The example `characters` shows it: https://docs.romevi.net/developers/character-switcher
- Resources can put entries in the phone's Contacts, Messages, News and seven more apps, each with its own data and actions, and make apps of their own: a page on the phone's screen, or a list in the phone's look. The example `phone-apps` shows it: https://docs.romevi.net/developers/phone
- A page of a resource can have the player's mouse while they go on walking and driving with the keyboard: https://docs.romevi.net/developers/pages
- Resources can take a screenshot from a place while the player keeps their own view, if the player allowed screenshots: https://docs.romevi.net/developers/captures
- Resources can read the weapon a player holds, and hear when it changes.
- A routing bucket can have its weather planned ahead, and tell what comes next: https://docs.romevi.net/developers/routing-buckets
- `Timer.ServerNow` is one clock the server and every player's game share, for countdowns that run alike for everyone.
- In-game functions can read a car's gears, for a gear display: https://docs.romevi.net/developers/vehicles
- Guides for porting resources from other platforms: https://docs.romevi.net/developers/migrating
- The reference lists the flags and fixed values the game's natives take, and the editor extension offers them by name while you write.

**Better**
- Grenades reach 6 metres instead of 8 and rockets 7 instead of 10, as in the game. Steam, water and gas no longer kill.
- The doors the game's story keeps locked are always open, except those a resource locks. Stamina is the game's own; resources can still change it for a player or a bucket.
- The former way to write an interaction still works. The log hints at the new one, once for each resource.
- Interactions on a model also show on the server's own vehicles and people of that model.
- The guide to `server.toml` and the starter file list the game systems by what they control.
- Shots fired from a car, a motorcycle or a boat are shown to the players around.
- Other players' high beams light the road ahead.
- Street traffic keeps its speed when another player's game takes it over.
- A car no longer knocks over another player's figure it never hit.
- A shared vehicle, person or object that is put somewhere else appears there at once and no longer slides across the map.
- A game whose network refuses the fast way of sending joins with the plain one.
- `Nui.SetFocus(player, false, true)` gives a page the mouse, where it used to give nothing. To give everything back, call `Nui.SetFocus(player, false)`.
- The natives for doors and windows ask you to try again while a car's model is still loading.

Everything in detail: https://docs.romevi.net/developers/migrating
