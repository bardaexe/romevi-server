# Shared population

Add `ensure dar_population` to `server.cfg`. This is a **server-only Lua 5.4
resource**; there is no client event for creating vehicles or NPCs.

Version 0.2.0 adds configurable density presets for a busier, normal-game-style
mix of pedestrians, driving AI and parked cars. These are development targets,
not an exact reproduction of the game's full ambient population:

| Preset | Pedestrians | Moving cars | Parked cars |
| --- | ---: | ---: | ---: |
| off | 0 | 0 | 0 |
| low | 6 | 4 | 2 |
| normal | 12 | 8 | 4 |
| high | 24 | 16 | 8 |

Edit `Population.Presets` and `Density` to tune these targets. Density accepts
0.0–2.0 and floors fractional counts. Presets clamp to each group's measured
slots; a missing road/sidewalk catalog results in zero spawns, not invented
coordinates. Logs show both requested targets and available slot counts.

`Enabled` defaults to false until native clients and spawn areas have been
verified. Set it to true to apply the configured preset at startup. An authorized
runtime preset/count command is also an explicit enable action. Counts are
server-wide and do not multiply when another player connects.

Edit `config.lua` to set independent `Pedestrians.count`, `Traffic.count` and
`ParkedCars.count`; set `Preset = nil` to use these explicit counts at startup.
Add at least that many measured `slots` to each group. Each slot contains
`position={x,y,z}` and `heading` in radians. Models are
decimal **strings** so full 64-bit model hashes retain their exact value.
Traffic also needs a `driverModels` list. Defaults are zero until the host
has configured safe spawn areas; this resource does not invent road points.

Server console or authorized admin commands:

```
population pedestrians 6
population traffic 4
population parked 2
population preset normal
population density 0.75
population status
```

Commands apply immediately; edit the config to retain them after restart.
Explicit group-count commands switch to custom mode; select a preset again
before using `density`. Failed preset changes preserve the previous counts,
preset selection and database state. Changing density on `off` stays off.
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
In particular, the high preset does not guarantee 48 simultaneously visible
entities on one client. This resource does not enable experimental native
switches, make existing local NPCs shared, or finish ownership-handover QA.

`SetWorldPopulation(entries)` is also available to custom server resources.
It replaces **only the calling resource's** population and returns its count.
Entries follow the shared-world Spawn schema: `key`, `kind`, `model`, `pose`,
`task`, and optional `driver_model`. Calling it with `{}` removes that resource's
entities. It is unavailable without a Roleplay world. There is no death/health
report in the current population protocol, so timed NPC respawn and corpse
lifecycle are not implemented yet.
