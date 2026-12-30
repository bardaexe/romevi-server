---
title: Databases and backups
description: Keep your resources' tables in SQLite, MySQL, MariaDB or PostgreSQL, move them from one to the other, and make, check and restore backups.
audience: owners
order: 8
section: Running a server
---

# Databases and backups

A server works without setting up any database: everything it keeps is in files in its `db` folder.
Your resources' tables ([`Database`](ref:class/Database) in scripts) can be in a MySQL, MariaDB or
PostgreSQL database instead, and every server makes backups of all it keeps by itself.

## Which database

Stay with **SQLite**, the default, unless you have a reason not to. It needs no setup, no password
and no other program, and it is fast.

Choose **MySQL, MariaDB or PostgreSQL** when something besides the game server works with the same
tables, such as a website, or when your host gives you a database and keeps it for you. Ask your
resources' authors first: SQL written for one database does not always run on another. A resource
that only uses `Database.CreateTable`, `Database.Save` and plain SQL runs on all of them.

What the setting moves is the resources' tables, nothing else. Players' profiles, bans, the server's
key, the world, money, vehicles, `Storage` and `Files` stay in the `db` folder.

## Use MySQL, MariaDB or PostgreSQL

1. Make a database and a user that may do everything in it.

   ```sql
   -- MySQL and MariaDB
   CREATE DATABASE romevi CHARACTER SET utf8mb4 COLLATE utf8mb4_bin;
   CREATE USER 'romevi'@'localhost' IDENTIFIED BY 'a long password';
   GRANT ALL PRIVILEGES ON romevi.* TO 'romevi'@'localhost';
   ```

   ```sql
   -- PostgreSQL
   CREATE USER romevi WITH PASSWORD 'a long password';
   CREATE DATABASE romevi OWNER romevi;
   ```

   `localhost` is for a database on the same PC as the server. If it runs elsewhere, write the address
   the server connects from in both lines instead, such as `'romevi'@'192.168.1.20'`, so that nobody can
   log in from anywhere else.

   `utf8mb4_bin` makes text compare as it does in the other databases: `Bob` and `bob` are two names.

2. Name it in `server.toml`, and write the password in `secrets.toml`, which is the only file that may
   hold it.

   ```toml
   # server.toml
   [database]
   type = "mysql"      # sqlite, mysql, mariadb or postgres
   host = "127.0.0.1"
   name = "romevi"
   user = "romevi"
   ```

   ```toml
   # secrets.toml
   [database]
   password = "a long password"
   ```

3. Run `romevi-server check`. It connects with these settings and says what answered, or what is wrong.
4. If your resources have tables already, [move them](#move-your-tables).
5. Start the server.

Every key of `[database]` is in [server.toml, table by table](server-toml.md#database).

### Encryption

With `tls = "auto"` the connection is encrypted unless the database is on this PC or in a private
network. The database's certificate is always checked. If yours is signed by an authority of your own
(many hosts do that), name its file:

```toml
# server.toml
[database]
type = "postgres"
host = "db.example.com"
ca_file = "database-ca.pem"
```

`tls = "off"` sends everything, your players' data too, readable by anyone on the way. Use it only
where nobody is.

### When the database does not answer

- **At the start**, the server waits up to 30 seconds for it, then stops with the reason. A wrong
  password, user or database name stops it at once.
- **While it runs**, the players go on playing. A script's call to the database raises an error, and
  the server connects again as soon as the database answers.
- **A statement that takes longer than `timeout_ms`** (2 seconds unless you change it) is stopped, and
  raises. Only the thread that asked waits meanwhile.

`database` on the [console](console.md) shows where the tables are, the connections, what waits and the
last error.

## Move your tables

`database move` copies the resources' tables from SQLite to the database `server.toml` names.

1. Stop the server.
2. Set up `[database]` as above, and run `romevi-server check`.
3. Run `romevi-server database move`.
4. Start the server, and try your resources.

It reads every row back at the end and compares it with what it sent. The new database must not have
tables of the same names. When anything fails, the tables it made are removed again. The SQLite file
is never changed, so putting `type = "sqlite"` back undoes the move.

- A column gets the type its values have: SQLite lets any column hold anything, the others do not.
- For PostgreSQL, names become small letters, which is how it reads the names in your scripts.
- Views, triggers, `CHECK` rules and indexes over only some rows are not moved. The command names each,
  so you can make it yourself.
- The SQL in your scripts is not translated. See
  [SQL that runs on every database](../developers/storage.md#sql-that-runs-on-every-database).

## Backups

The server makes a backup every 24 hours and keeps the last 7. You need no other program for that, also
with MySQL, MariaDB and PostgreSQL. Players go on playing meanwhile.

```toml
# server.toml
[backups]
every_hours = 24    # 0 turns them off
keep = 7
folder = "backups"
```

Each is one `.zip` file. It holds:

| In it | Not in it |
| --- | --- |
| Players' profiles, bans and the server's key | `server.toml`, `secrets.toml` and the other settings |
| The world, money and vehicles | Your resources |
| `Storage`, `Files` and the resources' tables, in whichever database they are | Recordings of players, and logs |

A backup is refused when it would leave less than 1 GiB free on its disk. Remove old ones you made
yourself with `backup remove`, or name a folder on another disk.

A backup also waits when the computer has too little free memory for it: about 64 MiB more than the
players' profiles take. The server's log says so, and a backup by the clock is tried again after 5 minutes.

**Keep copies somewhere else.** A backup on the same disk does not survive that disk. Copy the folder to
another PC now and then, somewhere private: it has your players' data and the server's key in it.

### On the console

| Command | What it does |
| --- | --- |
| `backup` | What goes on, how the last one went, when the next is due |
| `backup now [note]` | Makes one now, with a note to find it by. The server never removes these by itself |
| `backup list` | Every backup, the latest first |
| `backup check <name>` | Reads one from beginning to end; the log says whether it is whole |
| `backup remove <name>` | Deletes one |
| `backup restore <name>` | Checks one, and puts it back at the next start |
| `backup cancel` | Takes that back |

While the server is stopped, `romevi-server backup now`, `list`, `check`, `remove` and `restore` do the
same from a terminal in the server's folder.

A hosting panel's own backup copies `db` while the server runs, and may catch a file in the middle of a change: rely
on the backups the server makes, or stop the server first (see [AMP](amp.md#resources-and-data)).

### In the panel

The page **Backups** of [the server panel](panel.md) lists them, makes one, downloads one to your browser,
deletes one, and puts one back. Whoever may do that needs the right `backups`.

### Restore one

**Restore only backups your own server made.** A backup replaces the players' profiles, bans and the
server's key, and for MySQL, MariaDB and PostgreSQL it holds SQL that runs in your database with
everything your user may do there. The check says that a file is whole, not who made it.

1. `backup list` shows the names.
2. `backup restore <name>` checks it. Wait until the log says that the next start puts it back.
3. Restart the server. Before it opens anything it makes a backup of what is there now (its name ends
   in `before-restore`), then puts the chosen one in place.

In the panel, choose **Put it back** on the backup's line. The page says what is replaced, and the server
checks the backup. When it is whole, the page offers **Restart and put it back** and asks once more, since
everyone who plays is disconnected. That button needs the right `power` too. Until the restart you can call
it off; any restart puts the backup back, a planned one or one after a crash too. How it went is in the log.

To undo it, restore the `before-restore` backup the same way. If the restore fails, the server starts
with the data it had, and the log says why. If the server is cut off in the middle, its next start goes
on with it, and after three times it gives up and puts the `before-restore` backup back.

- **Everything since the backup is gone**, for every player.
- If a file of the server is damaged, the `before-restore` backup keeps it as it was in its `damaged`
  folder, and the restore goes on.
- A backup goes back into the kind of database it was made from.
- Tables made since the backup stay as they are. PostgreSQL refuses the restore when such a table or
  view needs one that is replaced: remove it first.
- In MySQL and MariaDB, views, functions and events are not in the backup, and stay as they are in the
  database. In PostgreSQL views are in it, functions are not. `romevi-server backup now` names what was left
  out.
- In PostgreSQL, rights you gave other users on single tables have to be given again.
