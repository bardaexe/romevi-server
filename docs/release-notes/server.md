**Before you update**
- **`manifest.lua` no longer works: every resource needs a `manifest.toml`.** A folder with only a `manifest.lua` does not start, and the log names it. Your server installs this build by itself at its next restart, so change your resources before that. Build 15 shows the finished `manifest.toml` of each resource in its console, ready to copy: https://docs.romevi.net/developers/migrating#the-manifest-is-toml
- **You can now control your server from its page on the portal, and this is on from the start.** Only you can use it until you add people. To turn it off, write `enabled = false` under `[portal_control]` in `server.toml`: https://docs.romevi.net/owners/panel
- **Nobody has the game's aim help on your server unless you turn it on.** To have it as before, with each player's own choices, write `aim_assist = true` under `[game]`. You can also give everyone the same preset and strength: https://docs.romevi.net/owners/server-toml#more-about-the-game-systems
- **The server makes a backup every 24 hours and keeps the last 7**, in the folder `backups`. Look whether the disk has room for them, or change `[backups]`: https://docs.romevi.net/owners/databases-and-backups
- **Players are sent more often**, 40 times a second instead of 20, so the server uses more of your connection. If yours is slow, write `sync_rate = 20` under `[network]`.
- With the panel on or restarts planned, the server runs as two processes on Linux too. Stopping the service or `quit` ends both.
- `keystone:` is no longer a source of server mods, because Keystone only loads mods. Entries that name it now use the mod's GitHub project. The server says which line of `mods.toml` to change.
- Your settings and databases stay as they are. Players with mod 1.0.0 or 1.0.1 can still join. What a player's own game has to do needs a player who is up to date.
- This build also has several improvements to security, so update soon.

**New**
- The server panel on the portal: see how your server is doing, warn, kick and ban, start and stop resources, use the console, change settings with checks and go back to earlier versions, restart it, and see its statistics. Let others help, each with rights of their own. You open no port: https://docs.romevi.net/owners/panel
- A configuration for the hosting panel AMP by CubeCoders installs and starts the server and enters your license key, on Windows and Linux. It is new, and nobody has tried it in AMP yet: tell us how it went. https://docs.romevi.net/owners/amp
- Begin a server from a template: Empty, Freeroam or Roleplay basis: https://docs.romevi.net/owners/templates
- A new server puts players who join into the world, with a look, by the small resource `spawnmanager`, which is yours to change. It leaves players to any other resource that spawns them: https://docs.romevi.net/owners/resources
- Plan restarts at times of day under `[restarts]`. Players are warned before.
- Backups of everything the server keeps. Make, list, check and restore them with `backup` on the console, or in the panel.
- Your resources' tables can be in MySQL, MariaDB or PostgreSQL. `romevi-server database move` copies them there from SQLite: https://docs.romevi.net/owners/databases-and-backups
- Scripts can make tables and save rows in a way that works in every database, with `Database.CreateTable` and `Database.Save`: https://docs.romevi.net/developers/storage
- Tools can use the server's console over an encrypted connection, with a password (RCON). It is off until you set one: https://docs.romevi.net/owners/rcon
- Players can use the server's own commands from the game's chat, with a permission or with `/rcon` and the password. Allow your chat resource `console.chat` first. Commands that change the server need a permission of their own, for admins too: https://docs.romevi.net/owners/permissions
- Server mods can come from ViperMods: write `vipermods:` and the mod's id as its `source`. Your players then need the newest launcher: https://docs.romevi.net/owners/mods#vipermods
- `restart_server` restarts the whole server, from the console or from a resource you allow it.
- The extension for Visual Studio Code signs in to your server's console, restarts a resource when you save one of its files, and marks unknown names and wrong arguments while you type.
- `profiler` shows what each resource costs, and `profiler start` records which of its functions take the time: https://docs.romevi.net/developers/profiler
- Scripts can turn the aim help on or off for one player or one routing bucket, with `player:SetGameSystem('aim_assist', true)`: https://docs.romevi.net/developers/game-systems
- Vehicles have the same paint, livery and parts for every player. Scripts change them by the game's own names, with `vehicle:SetPaint`, `vehicle:SetLivery` and `vehicle:AddParts`, and hear when a player changed one: https://docs.romevi.net/developers/vehicles
- Resources can knock shared people down, who then get up by themselves, and give them a style for fist fights: https://docs.romevi.net/developers/peds-and-objects
- Developers can see everything their pages write to the console, and record their in-game functions, in their own game: https://docs.romevi.net/developers/debugging

**Improved**
- Other players and vehicles are shown closer to where they really are, and shared vehicles, people and objects move more smoothly on uneven connections.
- Scripts that only wait cost far less, and so do messages to pages.
- Personal vehicles keep what their owner bought in the game's shops.
- A slow database call no longer holds up other scripts: only the one that asked waits.
- A server that crashes is started again by itself, a few times.
- The console's log is kept in the folder `logs` for 30 days.
- `player:IsAllowed('command.quit')` and the like say what the game does: `command` alone, which admins have, is not enough for the server's own commands that change it.
- Errors and warnings of pages in `framework.log` name the resource, the file and the line.
- When a player has joined and no resource spawned them, the console says so and what to do.
- `test_ace` says when a permission is not enough for a player in the game.

**Fixed**
- Closing the server's window, pressing Alt+F4, signing out of Windows or shutting the PC down now stops the server as `quit` does: resources stop, everything is saved, players are told, and the license key is free at once. Before, Windows ended it in the middle, and the next start could wait up to 90 seconds for the key: https://docs.romevi.net/owners/install#7-stop-the-server
- A player who lost the connection while flying no longer comes back in mid-air.
- A player's cash could be counted twice after joining. It is counted once now, also for players with an older mod.
- A player's cash is no longer counted twice after joining, also for players with an older mod.
- On a server where no resource spawns players, the loading screen goes after about 20 seconds instead of a minute, and the server says so at its start.
- People and other players keep their clothes when a server gives them another skin, and change in one go. Now and then one of them may still lack clothes until the next change. The server puts the pieces of every skin in the order they go on, clothes before small details, so `GetSkin` may give them in another order: https://docs.romevi.net/developers/characters
- On connections that lose some packets, other players are no longer shown up to a second late.
