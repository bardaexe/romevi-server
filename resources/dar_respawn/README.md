# Roleplay respawn

Server-only Lua resource. Enable with `ensure dar_respawn`; `dar_core` starts
first through the manifest dependency. Story Co-op is left to its normal game
death flow.

The server checks accepted player motion for death, waits the configured delay,
then re-enters the same selected character through a fresh native-entry grant.
Character identity, balances, inventory and jobs are preserved. No death penalty
is applied. There is no client event that accepts an arbitrary player/spawn.

Edit `config.lua` for timing or a measured hospital `Spawn`. If `Spawn` is nil,
the resource uses `dar_core/config.lua`'s `Config.RoleplaySpawn`. Missing/invalid
coordinates refuse respawn instead of importing a Solo position.

Requires matched client/server builds with `IsPlayerDead` and native recovery
during character entry. A script download alone cannot resurrect the title's
dead actor. Reconnect also uses that recovery path. Native death/revive, repeated
death, reconnect, controls and resource restart still require live QA before
this resource is promoted to a release.
