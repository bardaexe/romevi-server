---
title: Set-up templates
description: Begin a server from a template, and make one of your own.
audience: owners
order: 7
section: Running a server
---

# Set-up templates

A template is a starting point: settings, permissions and resources that fit together. You use one on
the **Set-up** page of the [server panel](panel.md).

| Template | What you get |
| --- | --- |
| Empty | Players join and walk around; everything else is yours to add |
| Freeroam | A chat, cars, emotes and clothes in the whole of the map |
| Roleplay basis | Characters, money at the cash machines, a shop, cars and a phone, to build a roleplay server on |

Each of them puts players into the world with the same small resource, `spawnmanager`, which a new server has
already: [The resource that spawns players](resources.md#the-resource-that-spawns-players).

## Use one

1. Start the server once with your license key, so its panel is connected.
2. Open **Set-up**, pick a template, and give the server a name and its number of slots.
3. Look at the files it brings, and press **Use this template**.
4. Restart the server when the page asks for it.

Using a template writes `server.toml` and `permissions.toml` anew. The versions before are kept: take them back
under **Settings**, in the file's history. Three things stay as they are:

- your `secrets.toml` with the license key;
- the tables `[network]`, `[portal_control]`, `[restarts]`, `[database]`, `[backups]` and `[rcon]`;
- every resource you have already. A resource of the same name in the template is not copied.

## A template from somebody else

You can upload a template as a `.zip`. **Its scripts will run on your server**, so read them first: the page
shows every file, and marks the ones that are code. Nothing is put in place and nothing runs until you
press **Use this template**, and it takes exactly the files you were shown. Use only templates from
people you trust.

One uploaded template waits at a time: a new upload takes its place, and using it removes it.

## Make one

A template is a `.zip` with these files:

```text
template.toml
server.toml
permissions.toml
resources/
  spawn/
    manifest.toml
    server.lua
```

`template.toml` describes it:

```toml
# template.toml
name = "Freeroam"
description = "A chat, cars, emotes and clothes in the whole of the map."
author = "Your name"
# Resources it uses but does not bring.
needs = ["chat", "garage"]
```

- `server.toml` is a normal one, but without `[network]`, `[portal_control]`, `[restarts]`,
  `[database]`, `[backups]` and `[rcon]`. A template that has one of them is refused.
- `permissions.toml` gives rights to groups. A template that names single players, or lets everyone run
  every command, is refused.
- `resources/` holds the resources it brings, each with its manifest. None may be inside another. A
  template is refused when a folder it would make is there already without being that resource.
- Files may be scripts, pages, pictures, fonts, sounds and `.toml`, `.json`, `.sql`, `.md` and `.txt` files. A
  template with a program in it is refused.
- At most 2,000 files, and 128 MiB unpacked.
- Never put a password or a license key in one.
