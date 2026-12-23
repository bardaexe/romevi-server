# Moderating accounts

Administrators can run these commands. The server's owner, the portal account that holds the license, is always one; `permissions.toml` adds others by portal account id (the console's `players` shows each player's account id while the server runs; `romevi-server profiles` lists the accounts in the database, but only while the server is stopped):

```toml
[permissions.group.admin]
members = ["identifier.account:3f2a-77"]  # their portal account id
```

Players run commands through a resource: ROME VI has no chat of its own. A chat resource's page sends what the player typed to its server script, which runs it as that player with `player:RunCommand("/kick 3 reason")`. The answer reaches that resource's hook `Command.OnReply(function(player, text) ... end)`, for it to show in its page. See "Commands of your own" in [HOSTING.md](HOSTING.md).

- `/kick <player ID> [reason]` ends that player's current connection. The account can come back through the launcher.
- `/ban <player ID> [reason]` stores a ban on the player's account in the host's account database, ends the current connection and revokes the account's launcher leases.
- `/unban <account ID>` removes a stored ban. The reply to a successful ban gives the administrator that account ID.

On the host console the same commands work without the slash. Ordinary players cannot use them. A queued command is bound to the connection generations of both the administrator and the target, so once the target reconnects an older command against them no longer applies. Administrators cannot ban their own account, and the console can lift a ban.

No ticket gets past an account ban, neither one the server issued earlier nor a new portal join ticket. The ban keeps the account's characters, balances and inventories, and the player's single-player saves. The joining game gets a typed removal or ban error; the detailed reason stays in the server's moderation audit output.

Bans are enforced on accounts. Bans by device fingerprint or IP address are not implemented, and they would not replace account authentication. None of these commands makes a client trusted or vouches for it against cheating.
