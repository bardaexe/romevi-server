**Before you update**
- The configuration is TOML now: `server.toml`, `permissions.toml` and `secrets.toml` instead of `.cfg` files. The new server does not read a `.cfg` file and does not start without the new ones: `romevi-server init` writes them, and https://docs.romevi.net/owners/server-toml lists every setting.
- This build speaks protocol 42. A game or a launcher of an older version cannot join it, and a newer game cannot join an older server.
- Keep a copy of your server's folder before the first start.
- On Windows the server needs the Visual C++ runtime: https://docs.romevi.net/owners/install

**What works differently**
- Dead players come back by themselves after 8 seconds. A game mode with deaths of its own turns that off under `[death]`.
- The server holds every player's ammunition and keeps it between visits.
- A weapon a resource takes from a player leaves their weapon wheel too.
- Some of the game's native functions are no longer available to resources. The reference marks them.
- Names are no longer drawn over players' heads by the game; a resource can draw its own.
- `player:Notify` without a `kind` shows the game's help box at the top left. `kind = 'toast'` shows a line at the right.
- Pages of your resources reach only sites on the internet. A site whose name leads to a player's own PC or home network is refused.
- The server asks the portal for its players' names and pictures. Nothing a player's PC says of them counts.
- Telemetry has no setting any more. Every player reads what is recorded and accepts it before the first server.

**New**
- Players can join with ROME VI as a mod in their own game runtime.
- Resources are written in Pluto, a superset of Lua 5.5. Files keep their names: `manifest.lua` and `.lua` scripts. Nearly every resource runs as it is; `compatible_mode 'on'` in its manifest helps one that doesn't.
- Resources can find the parts of cars and people by name, tune one vehicle's power, top speed and grip, open garage doors, gates and vaults for everyone, attach players to things, choose how voices sound, and add pages to the pause menu.
- Broken and looted objects of the map, torn doors, burst tyres and missing windows are the same in every player's game.
- Every player sees the same traffic light at a junction at the same moment.
- The server holds what is in every vehicle's tank: the next driver goes on from the same level, and no player's game can fill one by itself. A resource fills a tank with `vehicle:SetFuel`.
- You decide whether the items the game lays out can be taken, and whether shops, registers and safes can be robbed.
- A resource says in its manifest what it wants of players and why: screenshots, recordings, their email address, their about text, files while they play, sites on the web. The launcher asks them once, before they join, and a no keeps nobody out: https://docs.romevi.net/developers/manifest
- Resources can take screenshots of a player's game and record it with its sound, if the player allowed it. A PC without an H.264 encoder is recorded too, with a smaller picture, and pages can play the file: https://docs.romevi.net/developers/recordings
- Resources can record a player's voice, if the player allowed it before joining, and play a recording to players. The launcher lists a recording for as long as it runs, and the player can end it there.
- Players' mouths move while they talk on voice. `talking_faces = false` under `[voice]` turns it off.
- Bots for testing, with health and armour: they take hits, die, and shoot at a player with the weapon a resource gives them.
- A relay for servers that cannot open a port, and a container image.
- A map may stand far outside the game's own world, up to 30,000 m from the map's centre. Thrown and fired things live there too once the resource says which box its map fills: https://docs.romevi.net/developers/custom-assets
- A resource can keep a blip's icon on the big map however far out a player zooms.
- Resources can draw text on each player's screen in the game's own fonts: https://docs.romevi.net/developers/screen-text
- Resources can play the game's particle effects, once or lasting, for every player near them: https://docs.romevi.net/developers/particle-effects
- Resources can draw the game's own kind of interface movies (`.gfx`): https://docs.romevi.net/developers/game-movies
- Resources can show a page on the screen of one of the game's own props. In-game functions find such props by model.
- Players can use a page that stands in the world with the mouse and the keyboard, as a page on the screen: https://docs.romevi.net/developers/world-pages
- A resource's fire can burn for a set time and be put out, and players who arrive later see it.
- Resources can bring a dead ped back to life, make peds flee or cower, sound a car's alarm, and open or lock single items for one player.
- Resources hear when a player comes into another player's view and when they leave it.
- An arrested player can move again after 5 seconds. `arrest_release = false` under `[game]` leaves that to your own jail.
- 16 more of the game's native functions are available to resources.
- `Native.Struct` works for many more natives: about 150 structs are described field by field in the reference.
- Resources can open, shut, read and take off every door of a vehicle, numbers 0 to 31, not only the first six.
- A server takes up to 2048 players. How many yours carries depends on its PC, your resources and how many players are in one place. In our test 512 simulated players kept the full pace, spread out in small groups or standing in crowds of 128, also with 8 of each crowd talking at once; that last case used nearly all of the four processor cores the server had there. More than 512 were not measured.
- The server answers its players on several processor cores, as many as they need at a time, the network's encryption and speech included; resources' scripts still run one piece at a time. `server.threads` in server.toml limits it, and `status` on the console shows how busy it is.
- Signed-in players count per account, not per address, so any number of them can share one address.
- You can set how many connections one address may open at once, up to 4160: `connections_per_address` under `[players]`. The log says when that limit turns connections away.
- Behind a proxy that forwards players from its own addresses, list those: `shared_addresses` under `[players]`.

**Improved**
- The slot of a player who leaves, or whose game crashed, is free at once. The console shows each step of a join, why a join was refused, and how a player left.
- `Player.OnLeft` gives `'left'` for a player who left on purpose; `'disconnected'` is only a lost connection.
- A resource that does not start is listed by `resources` on the console, with its reason.
- Resources start faster: the server prepares its own script files once instead of for every resource.
- The server window says when a message from a player's game could not be understood.
- The server says at start how much network buffer the system gives it, and on Linux how to raise it when it is too small for a busy server.
- The server says when your internet provider shares one address among its customers, so that no port can be opened, and what works then.
- Moving pages are drawn with the game's own frames.
- Notices are shown whole, up to 200 letters, instead of being cut.
- The map marker of a far player or vehicle glides across the map and no longer jumps once a second.
- The game no longer keeps every particle effect it ever showed in memory.
- The natives reference and the editor extension name nearly every parameter after what it does.
- A native given a value it cannot take is refused before the call, and the error says what to give instead. Text for an `Any` parameter is refused: give the number, or a name's hash (`Hash.Of`).
- A connection that nobody uses is closed after 90 seconds.
- When a player's game hangs or loads, the people, vehicles and objects it moved go on in another player's game nearby, or wait where they are.
- Pages and radio reach a site on the web only with the player's own yes.

**Fixed**
- Shots, hits, getting into vehicles and picking things up no longer go missing now and then when several things happen at the same moment.
- Shots and hits reach the server in every game.
- The rounds a server gives a player are the rounds their weapon really has, and both stay the same while they shoot and reload.
- Players can shoot at each other whatever character they play.
- Every player sees the people of the streets and the drivers in their cars.
- A player who dies falls and stays down for everyone until they spawn again.
- A person, vehicle or object that a script moves by a few metres is at its new place for every player.
- A car that another player's game takes over while it drives goes on without a jump, and traffic a little farther away no longer jumps back and forth when several players are around.
- A script that makes a car and puts the player in it at once seats them every time.
- A resource can read its own PNG pictures, for the phone's icons and albums.
- Animations of peds are seen by every player near, not only by one of them.
- Respawning far away no longer drops a player through ground that is still loading.
- `Model.Learn` and `Model.GetSize` no longer miss a model a resource asks for right after the first player joined.
- A resource that stops gives the player back what it changed: they are no longer left invisible, frozen, invincible or with a faded screen.
- Every door of a vehicle opens, shuts and comes off the same for everyone.
- Natives that take a whole number, such as a bone, a count or a hash, no longer refuse it at random.
- `DELETE_ENTITY`, `REMOVE_BLIP` and other natives that read a handle through a pointer get the one a resource gives them.
- A mistyped name on a player in a script is named in the error, with the name you may have meant.
- Long notifications were cut for players who use larger text in the game's settings.
- Headings and rotations are degrees in every function of ROME VI, given and taken, and every game shows what a resource turns as asked. Only the game's own natives count radians.
- A player whose game takes the server's messages too slowly no longer makes the server use more and more memory.
- With UPnP on, the server on Windows no longer gives up the search for your router too early.
- On Linux, a power cut while the server installs a new build no longer leaves its folder without the program.

Everything in detail: https://docs.romevi.net/owners/updating and, for script developers, https://docs.romevi.net/developers/migrating
