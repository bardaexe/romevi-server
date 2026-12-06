# SDK smoke test

Start the resource through the normal server resource configuration. It has no
dependencies and uses the resource name at runtime, so the template can be copied
under another valid resource name. Enable only one copy: command names are global.

The client makes one automatic attempt after observing a usable local player and
finite world coordinates (up to 30 one-second readiness attempts). Server console
commands are `sdktest <player id>` and `sdkclear <player id>`. In game, use `sdktest`
and `sdkclear` without arguments; they operate only on the command sender.

Each test prints separate PASS, FAIL, and WAIT observations on the client and
server. It checks JSON, the callable resource export registry, CreateThread/Wait,
SetTimeout, a source-bound nonce round-trip, and server resource KVP read/write.
The KVP probe restores the previous string at the fixed key `sdk_smoke_probe`;
when initially absent, the key remains as an empty string because no delete API
is currently exposed. Repeated probes do not create more keys.

The client waits up to 20 half-second readiness attempts for the player and named
blip APIs. An older build or an unavailable world reports WAIT. The native probe
creates an objective-style blip five metres east of the observed local player,
checks existence, applies scale 1.2, removes it, and checks nonexistence. A separate
objective marker remains for 30 seconds so a person can open the map and inspect
it. Custom map labels are not currently supported.

`map_visibility` always requires manual confirmation and never automatically
reports PASS. A valid handle and accepted scale do not prove that the game drew
the marker. Server logs identify client observations as client-reported; the
nonce validates sender correlation, not the truth of a modified client's claims.

Runs are limited to one test per player per 10 seconds; clears have a two-second
interval. Only one server challenge is active per player. It expires after 20
seconds, and a missing server acknowledgement produces client WAIT after five
seconds. Requests do not retry indefinitely. A clear cancels a pending client
run, reruns remove the previous marker before creating another, disconnects
discard server state, and resource stop attempts to remove the owned blip.
If native cleanup fails, the client retains the handle and reports the failure
instead of claiming that removal succeeded.

For live verification, observe each server and client check, open the map during
the display window, run `sdkclear`, then rerun the test. Test a resource stop with
a marker present and a disconnect while a challenge is active. The diagnostic
does not damage, teleport, change player inventory, or alter economy data.

The SDK `check` command validates the literal manifest, paths, and sizes. It does
not parse or execute these Lua scripts or verify the running game.
