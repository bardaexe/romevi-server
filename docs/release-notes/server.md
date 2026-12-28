**Before you update**
- Nothing to change: your settings and your resources stay as they are. Players with the game of 27 December can still join.
- What a player's own game has to do, such as a page with the mouse alone or a screenshot from a place, needs a player whose ROME VI is up to date too.

**New**
- A page of a resource can have the player's mouse while they go on walking and driving with the keyboard: https://docs.romevi.net/developers/pages
- Resources can take a screenshot from a place while the player keeps their own view, if the player allowed screenshots: https://docs.romevi.net/developers/captures
- Resources can read the weapon a player holds, and hear when it changes.
- A routing bucket can have its weather planned ahead, and tell what comes next: https://docs.romevi.net/developers/routing-buckets
- `Timer.ServerNow` is one clock the server and every player's game share, for countdowns that run alike for everyone.
- In-game functions can read a car's gears, for a gear display: https://docs.romevi.net/developers/vehicles

**Better**
- Shots fired from a car, a motorcycle or a boat are shown to the players around.
- Other players' high beams light the road ahead.
- Street traffic keeps its speed when another player's game takes it over.
- A car no longer knocks over another player's figure it never hit.
- A shared vehicle, person or object that is put somewhere else appears there at once and no longer slides across the map.
- A game whose network refuses the fast way of sending joins with the plain one.
- `Nui.SetFocus(player, false, true)` gives a page the mouse, where it used to give nothing. To give everything back, call `Nui.SetFocus(player, false)`.
- The natives for doors and windows ask you to try again while a car's model is still loading.

Everything in detail: https://docs.romevi.net/developers/migrating
