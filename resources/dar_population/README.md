# Shared population

Add `ensure dar_population` to `server.cfg`. This is a **server-only Lua 5.4
resource**; there is no client event for creating vehicles or NPCs.

Edit `config.lua` to set independent `Pedestrians.count`, `Traffic.count` and
`ParkedCars.count`. Add at least that many measured `slots` to each group;
each slot contains `position={x,y,z}` and `heading` in radians. Models are
decimal **strings** so full 64-bit model hashes retain their exact value.
Traffic also needs a `driverModels` list. Defaults are zero until the host
has configured safe spawn areas; this resource does not invent road points.

Server console or authorized admin commands:

```
population pedestrians 6
population traffic 4
population parked 2
```

Commands apply immediately; edit the config to retain counts after restart.
Counts cannot exceed the group's configured slots or the server's 512 entity
budget. Failed changes leave the previous population intact. Existing matching
slots keep their shared entity IDs, movement and ownership. Reducing a count
removes only this resource's excess entities; stopping the resource cleans up
its population. Other resources' entities and persistent player cars remain.

Clients receive the same server-issued entities and ownership generations;
one eligible client simulates each pedestrian or car/driver. The current
native client adapter is experimental and must be enabled and verified by
the game package. Limits currently include 24 visible entities and 8 simulation
reports per client; raising counts does not bypass those budgets.

`SetWorldPopulation(entries)` is also available to custom server resources.
It replaces **only the calling resource's** population and returns its count.
Entries follow the shared-world Spawn schema: `key`, `kind`, `model`, `pose`,
`task`, and optional `driver_model`. Calling it with `{}` removes that resource's
entities. It is unavailable without a Roleplay world. There is no death/health
report in the current population protocol, so timed NPC respawn and corpse
lifecycle are not implemented yet.
