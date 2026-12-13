# Account moderation

Administrators can run these commands. The server's owner, the portal account that holds the license, is always one; `permissions.cfg` adds others by portal account id (the console's `players` shows each player's account id while the server runs; `romevi-server profiles` lists the accounts in the database, but only while the server is stopped):

```
add_principal identifier.account:<portal account id> group.admin
```

Players run commands through a resource: ROME VI has no chat of its own. A chat resource's page sends what the player typed to its server script, which runs it as that player with `ExecuteCommand("/kick 3 reason", player)`. The answer is raised on the server as `romevi:commandReply` (the player, then the text) for that resource to show in its page. See "Commands of your own" in [HOSTING.md](HOSTING.md).

- `/kick <player ID> [reason]` removes the current connection. The account can reconnect through the launcher.
- `/ban <player ID> [reason]` saves an account ban in the host's accounts database, removes the current connection, and revokes that account's launcher leases.
- `/unban <account ID>` removes the saved ban. The successful ban response gives the administrator this account ID.

The host console accepts the same commands without the slash. Normal players cannot use them. A queued command is bound to the administrator and target connection generations; reconnecting invalidates an old target command. Administrators cannot ban their own account. The host console can reverse a ban.

Existing server tickets and new portal join tickets cannot bypass an account ban. Characters, balances, inventories and single-player saves are retained. The connecting game receives a typed removal or ban error; the detailed reason stays in the server's moderation audit output.

This implementation enforces account bans. Device fingerprints and IP bans are not implemented yet; they are not substitutes for account authentication. These commands do not make a client trusted or provide anti-cheat attestation.
