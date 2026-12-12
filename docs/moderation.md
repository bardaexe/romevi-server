# Account moderation

Administrators, as your resources identify them by verified account identifier (`romevi:<profile id>`, the same on every server for one portal account), can use these commands in multiplayer chat:

- `/kick <player ID> [reason]` removes the current connection. The account can reconnect through the launcher.
- `/ban <player ID> [reason]` saves an account ban in the host's accounts database, removes the current connection, and revokes that account's launcher leases.
- `/unban <account ID>` removes the saved ban. The successful ban response gives the administrator this account ID.

The host console accepts the same commands without the slash. Normal players cannot use them. A queued command is bound to the administrator and target connection generations; reconnecting invalidates an old target command. Administrators cannot ban their own account through chat. The host console can reverse a ban.

Existing server tickets and new portal join tickets cannot bypass an account ban. Characters, balances, inventories and single-player saves are retained. The connecting game receives a typed removal or ban error; the detailed reason stays in the server's moderation audit output.

This implementation enforces account bans. Device fingerprints and IP bans are not implemented yet; they are not substitutes for account authentication. These commands do not make a client trusted or provide anti-cheat attestation.
