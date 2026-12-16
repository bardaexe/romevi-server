<!-- B-i §11: to be rewritten -->
Administrators can run these commands. The server's owner, the portal account that holds the license, is always one; `permissions.cfg` adds others by portal account id (the console's `players` shows each player's account id while the server runs; `romevi-server profiles` lists the accounts in the database, but only while the server is stopped):

```
add_principal identifier.account:<portal account id> group.admin
```

Players run commands through a resource: ROME VI has no chat of its own. A chat resource's page sends what the player typed to its server script, which runs it as that player with `ExecuteCommand("/kick 3 reason", player)`. The answer is raised on the server as `romevi:commandReply` (the player, then the text) for that resource to show in its page. See "Commands of your own" in [HOSTING.md](HOSTING.md).
<!-- B-i §11: to be rewritten -->
