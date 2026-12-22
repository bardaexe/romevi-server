# The game's texture stores, and our textures in them

How the game keeps its hashed textures, and how a player's game adds the `.dds` textures a
server's resources stream (`crates/romevi-game/src/texture_store/`, `crates/romevi-client/src/
assets/textures/`). Every address is an RVA in build 1.0.2.1, read from the game's code; the
first bytes of each function called are in `texture_store/code.rs` and checked before the first
call.

## 1. The short version

- The game keeps most of its textures in **texture stores**: files with the extension `ttpf` and
  the magic `ETPF`. A model's material names a texture by a 64-bit key, looked up in every store.
- The key is the first 64-bit half of MurmurHash3 x64_128, seed 0, of the name with `A-Z` lowered
  and `\` turned into `/`: `romevi_natives::texture_key`, the same function as `model_key`.
- **Alias tables** (magic `EDUP`, extension `tdup`) redirect one key to another, and are looked
  up before the stores.
- The game loads stores and alias tables while it runs, with its own functions, which take its
  locks and wait for texture streaming to be idle. It unloads them only as a stack, back to a
  mark.
- A store may be a plain, uncompressed file: the game's own are wrapped in a compressed container
  (`RDS5`), and the same reader takes a file without it.
- So resources stream ordinary `.dds` files. Each player's game builds a store file from them on
  its own disk, loads it with the game's loader, and binds names with an alias table loaded with
  the game's alias loader. Residency, mip streaming and the upload to the card stay the game's
  (and the runtime's) own: nothing touches a texture object, a descriptor or the card.

## 2. The store table

| What | RVA | Notes |
|---|---|---|
| Store count (`u32`) | `0x929CF18` | The loader traps (`int3`) at 255 |
| Store pointers (`[255]`) | `0x929CF20` | One 0x38-byte record each |
| Store table lock (read/write) | `0x929CF00` | Low byte readers, bit 24 writer |
| Per-store texinfo arrays | `0x98D4B40` | Index is store + 1 |
| Total textures (`u32`) | `0x929D718` | |
| "Index built" flag (`u8`) | `0x929DF18` | Every load clears it |
| Index bucket counts (`u16[4096]`) / pointers | `0x929DF20` / `0x929FF30` | Bucket = key & 0xFFF |
| Alias table count (`u32`) / pointers (`[255]`) | `0x929FF20` / `0x929D720` | |
| Mount mutex | `0x98CC238` | Taken by every store or alias load and unload |
| The game's mark (`u32`) / "mark taken" (`u8`) | `0x98CC2A0` / `0x98CC2A4` | `(alias tables << 16) \| stores` |
| Texture streaming mutex | `0x9C3E040` | |
| The device stores are opened with (pointer) | `0x9C3E068` | Set at each load to the path's device |
| The device stream reads use (pointer) | `0x9C3E080` | Always the `g:` device |
| Graphics-ready value the loader tests | `0x9C3E060` | |
| `g:` device (static) / its vtable | `0x78F5E80` / `0x62FC550` | Its file handles are objects (section 5) |
| `R:` and `t:` device (static) / its vtable | `0x78F5EB0` / `0x62FDAE0` | Its handles are raw Win32 handles |
| Texture classes (56 bytes each) / count | `0x9C3E1D0` / `0x92A7F30` | Index 12 bits |
| Resident slots (pointer to 16-byte slots) | `0x9C3E108` | Slot index 16 bits |

A store record (0x38 bytes, written by `0x3BDD340`):

| Offset | What |
|---|---|
| `+0x00` | Texinfo array, 8 bytes per texture: class index (low 12 bits of the dword), store index (byte `+4`), resident slot (word `+6`, 0 = not resident) |
| `+0x08` | The file object (section 5) |
| `+0x10` | Keys, sorted ascending (`u64` each) |
| `+0x18` | First page of each texture in the file, 21 bits each, three per `u64` (`0x55C5000` writes, `0x4ED3230` reads) |
| `+0x20` | Count (`u32`). `+0x24` JOAAT of the path the store was loaded by |
| `+0x28` | 1024 `u16` bucket starts by the key's top 10 bits, only when the count is 0x801 to 0xFFFF |
| `+0x30` | Enabled (1). `+0x31` shard mask, `+0x32` shard value: the store answers only keys with `(key & mask) == value` |

The shard pair comes from the file name: digits on both sides of an underscore
(`<value>_<mask>`). The loader zeroes both when a key of the file does not fit, and **traps**
when the value is above the mask or mask + 1 is no power of two (`0x3BDD6B3`). Our file names
are hex digits only, and every path is checked for an underscore between digits before it is
handed to the loader.

## 3. Loading and unloading

| Function | RVA | What |
|---|---|---|
| Data-file mount callback | `0x1ACD720` | Data file type `0x1EB` loads a store, `0x250` an alias table |
| `load_store_locked(name)` | `0x1ACD760` | Takes the mount mutex, calls the next |
| `load_store_by_name(name)` | `0x1ACD7A0` | Refuses when `[0x9C3E060]` is 0; builds `<name>.ttpf`; sets `[0x9C3E068]` to that path's device; calls the next |
| `load_store_file(path) -> bool` | `0x3BDD340` | The loader proper |
| `load_alias_file(path)` | `0x1ACD830` | Opens the path as an ordinary file stream (`0x1972D70`), reads `EDUP` |
| `load_alias_locked(name)` | `0x582C370` | Mount mutex, path `"%s.%ctdup"`, then the above |
| `truncate(mark)` | `0x3BDD9F0` | Removes stores above `mark & 0xFFFF` and alias tables above `mark >> 16`, then rebuilds the index |
| `truncate_to_game_mark()` | `0x3E43900` | Mount mutex; `truncate([0x98CC2A0])` when the mark was taken. Called when the session content shuts down (`0x275A550`) |
| `take_mark()` / `current_mark()` | `0x586E550` / `0x586E5A0` | `(alias count << 16) \| store count` |
| `rebuild_index()` | `0x5589860` | Alias tables first, then stores in order; a key already there is kept |
| Mutex lock / unlock | `0x4B40` / `0x4D9DAB0` | Both take the mutex's address (a recursive mutex) |
| Wait for texture streaming to be idle | `0x20CF800` | Loops with a 1 ms sleep while `0x4FD22D0(1)` |

What `load_store_file` does, in order: locks the texture streaming mutex, waits for streaming to
be idle, takes the store table's write lock, returns true if a store of the same path hash is
loaded (`0x1800B10`), opens the file with the device in `[0x9C3E068]` (vtable `+0x28`), reads the
16-byte header and refuses anything but `ETPF` with flag bit 1, reads the entries and the keys,
makes or finds a class per entry (`0x51FB680`), sorts by key, fills the record, clears the
"index built" flag, unlocks. `load_alias_file` takes the same two locks and clears the same flag.
`truncate` takes them too, **traps if a store it removes still has a resident texture**, and with
a mark equal to the current counts removes nothing and only rebuilds the index.

The game loads and unloads stores and tables while it runs: some at start, some later below its
mark, and some above it, which the end of its session content removes.

## 4. The lookup

| Function | RVA | What |
|---|---|---|
| `find(key) -> texinfo*` | `0x4F66AC0` | No lock of its own |
| `find_locked(key)` | `0x4F66960` | Read lock unless this thread holds it (TLS `+0xB20`). Materials call it as they load, to resolve their keys |
| `resolve_alias(key) -> key` | `0x3BDCF50` | The alias tables only, with the read lock |
| Texinfo to key / to first page / to file object | `0x50E2130` / `0x4ED3230` / `0x55C4FE0` | |

With the index built: bucket by the key's low 12 bits, binary search on bits 23 to 63, entry
holds the store (8 bits) and the index in it (**15 bits**: a store of ours holds at most 32,767
textures). Without it: every alias table in order (a hit swaps the key for its target, once),
then every enabled store in order. In both, the **first store wins** and an **alias wins over a
store's own key**. So a store of ours cannot override a key the game has, and an alias can.

An earlier alias table wins over a later one: a key the game already aliases cannot be aliased
again by us; its **target** can, and `resolve_alias` gives the target.

The key function: `hash64(kind, string)` is `0x4F66800`; kinds 1 and 2 are `0x4F66DE0`:
MurmurHash3 x64_128 (constants `0x87C37B91114253D5`, `0x4CF5AD432745937F`), each byte first
passed through the table at `0x65B23B0`, which changes exactly 27 bytes: `A-Z` to `a-z` and `\`
to `/`. The names `test` (`0xAC7D28CC74BDE19D`) and `overpassmedium` (`0xC78E6FB422B99E99`) are
keys of the game's stores. Names are not kept in memory.

## 5. The file

The `g:` device opens a path through `0xE4E9D0`: a cache by path hash, else `0x28C8BE0`
(`GetFileAttributesW`, then the DirectStorage factory's `OpenFile`, vtable `+0x20`), then the file
object's constructor `0xF435F0`:

- it opens the file itself too (unbuffered), reads the first 4 KiB;
- `RDS5` (`0x35534452`) at the start: a compressed container. Chunk count at `+4`, logical size
  (40 bits) at `+8`, then 8 bytes per chunk (compressed offset in 256-byte units, mode in bits 26
  to 29, logical 4 KiB page in bits 30 to 51);
- anything else: a plain file. No chunk table, the Win32 handle kept, the size the file's size.
  Stream reads of a plain file (`0x4FFD520`, the branch at `0x4FFD7AB`) are DirectStorage
  requests with no compression, source offset = logical offset.

The file object: `+0x00` DirectStorage file, `+0x08` size, `+0x18` position, `+0x20` chunk table,
`+0x28` chunk count, `+0x30` Win32 handle (`-1` for `RDS5`), `+0x38` the first 16 logical bytes.

**Why the device matters.** Mip reads go through `[0x9C3E080]`, always the `g:` device (vtable
`+0x228`, `0x28C9730`), and treat the store's handle as a `g:` file object. A path on `R:` gives
`load_store_by_name` the `R:` device, whose handle is a raw Win32 handle: the first mip read
would crash. So `0x1ACD7A0` is never called: `0x3BDD340` is called directly with the mount's
path while `[0x9C3E068]` is the `g:` device. The `g:` open does not look at the drive; it hands
the path to `GetFileAttributesW`, `CreateFileW` and DirectStorage, all of which the runtime
serves through its file layer.

The logical layout of an `ETPF` file:

| Offset | What |
|---|---|
| `0x00` | `45 54 50 46` (`ETPF`) |
| `0x04` | `0x7A` in the game's own. Not tested by the loader; ours have the same |
| `0x05` | Flags. Bit 1 (`0x02`) must be set |
| `0x06` | 0 |
| `0x08` | Count (`u32`). Above 0xFFFF the loader traps |
| `0x0C` | Size of a block after the keys that the loader skips (`u32`). Ours: 0 |
| `0x10` | Count entries of 16 bytes: the class key (`u64`), then a `u64` whose bits 0 to 20 are the texture's first 4 KiB page. Its bits 37 and up are part of the class (zero in every class we write) |
| then | Count keys (`u64`), in the entries' order. The loader sorts |
| pages | Each texture's bytes at its page. Ours start each texture on a 64 KiB boundary, and the file ends on one |

The class key (`0x51FB680`):

| Bits | What |
|---|---|
| 0 to 13, 14 to 27 | Width - 1, height - 1 |
| 28 to 31 | `a`: mip levels in the tail (the set that is always loaded) |
| 32 to 34 | `b`: mip levels above the tail that load one by one. Levels = `a + b` |
| 35 to 41 | The DXGI format number (71 BC1, 77 BC3, 80 BC4, 83 BC5, 95 BC6H, 98 BC7, 28 RGBA8, 87 BGRA8, and the sRGB ones) |
| 42 to 52 | Depth or array size - 1. 53 to 54: dimension (1 = 2D) |
| 56 to 58 | `n`: how many level sets reload whole |

A class record: `+0x00` the key, `+0x08` the 14-byte texture description (width, height, depth,
dimension, format, swizzle mode 5 or 9, levels), `+0x16` 64 KiB blocks, `+0x18` four page
offsets, `+0x20` four page counts, `+0x28` slices, `+0x2A` pages in place, `+0x2C` total bytes.
File offset of a level set = `(first page + slices * offset[set]) * 4096` (`0x4ED31E0`).

The bytes are in the console's tiled layout (swizzle mode 5 = 4 KiB blocks, 9 = 64 KiB), the
whole chain smallest level first; the runtime detiles them on the way to the card.
`texture_store/tile/` (ported from the runtime, GPL) lays a texture out the same way.

The alias table (`EDUP`, read by `0x1ACD830`): `u32` magic `0x50554445`, `u32` count, then count
pairs of 16 bytes (key `u64`, target `u64`). The loader keeps the order and the lookup
binary-searches, so ours are sorted by key with each key once. The loader builds a bucket table
only for counts of 0x401 to 0xFFFF; an empty table is legal.

## 6. The four class families we write

Only shapes the game itself uses, with every class bit of the second entry word zero:

| Family | `a`, `b`, `n` | Swizzle | The game uses it for |
|---|---|---|---|
| Small | levels, 0, 1 | 5 | Whole texture up to 64 KiB, 1 to 8 levels |
| Pair | levels - 1, 1, 2 | 5 | Up to 96 KiB, 2 to 10 levels |
| Single | 0, 1, 0 | 9 | One level, up to 2048 x 2048 BC7 (4 MiB) |
| Chain | levels - 3, 3, 0 | 9 | 512 x 512 to 4096 x 4096 with the chain down to 4 x 4, third level at least 64 KiB |

Page offsets and counts follow from the tiled layout: in swizzle 5 the sets are nested and all
start at offset 0 (count 0 the whole chain, count 1 the chain from level `b`); in swizzle 9 each
level above the tail has its own range, the tail is at offset 0 and the largest level last, and
all pages are in place. `texture_store/class_tests.rs` holds seventeen of the game's own classes,
every family and format, and checks each comes out the same.

The server checks a `.dds` against these families without the tiling code
(`romevi_session::assets::dds`, `laid_out_bytes`): each level padded on both sides to the
block's longer side, and the shared block of the small levels started only where a level is at
most half the block's shorter side. That is never less than the tiled size, and equal for square
textures; the lower limit (Chain's third level) is checked on the plain size, which the tiling
never makes less. The game's side checks the tiled sizes again (`texture_store::class`), and a
test in `romevi-client` walks every size and format the server takes to show that each fits its
family there too.

## 7. Residency and the card

Not touched; listed so nobody adds a shortcut later.

- A material's keys are resolved to texinfo pointers when it loads (`find_locked`). Residency is
  asked per texinfo; `tex_mip_residency_update_q` (`0x122CE0`) runs on the stream tick's thread
  under `0x9C3E040`, allocates a range, reads `(file object, file offset, size)` with
  `0x1941B0`, and `tex_mip_commit_levels_q` (`0x43C4850`) / `tex_mip_swap_in_levels`
  (`0x43C4BF0`) make the texture and its views.
- Each change of a texture's level set makes new views and publishes the record again. A
  descriptor written from outside is overwritten at the next level change, and written from our
  thread it races the stream tick. That is why a replacement redirects the **key**, never the
  descriptor, and why it shows on what loads after it.
- The runtime replaces these functions whole and serves uncompressed DirectStorage requests.

## 8. Limits that follow

| Limit | Value | From |
|---|---|---|
| Stores in the game | 254 | The trap at 255 |
| Alias tables | 254 | The same |
| Textures in a store of ours | 32,767 | The index's 15 bits |
| Classes | 4096 | The texinfo's 12 bits |
| Store file size | 8 GiB | 21-bit page |
| Path the loader takes | 250 bytes | Its buffer of `0xFB` |
| Stores of ours loaded in one run | 16 | Our own bound: stores are never unloaded |

## 9. What a game does

On the texture thread (`romevi-textures`), whenever the placed `.dds` files change: each new
file is read, checked again, tiled, and put in a **new store file** holding only the content
keys no store of this run has yet: `<mount>\stores\<16 hex digits>.ttpf`, the digits from BLAKE3
over the content hashes and a builder version, written under a temporary name and renamed, and
kept when it exists with the right length. A texture's key in our stores is
`model_key("romevi:" + its BLAKE3 hex)`, so the same file is one texture whoever streams it.

On the game's main thread, one step a frame under the native lock and the mount mutex
(`texture_store::routes`, tested against a fake game):

1. **Gate**: the build is the known one, graphics are up, the stores' device is `g:`, the counts
   agree with `current_mark()`. Otherwise wait, or (for the build) refuse.
2. **Load** a store not loaded yet; require that the loader said yes, the count grew by one, the
   new record's count is ours and `find_locked` finds its first texture. Put the device back if
   the load changed it. A refused store is never retried.
3. **Survey** each name: `resolve_alias` and `find_locked`, before our table binds it.
4. **Bind**: the pairs follow from the survey (a name the game has only when it is listed in
   `replace` or the server's map; an aliased name binds its target). The texture thread writes
   the table; then our old table is taken off the top with `truncate((its index << 16) | store
   count)` (only ours, only when it is the top one: otherwise the game must restart), the new
   one is loaded with `0x1ACD830`, and `truncate(current mark)` rebuilds the index.
5. **Watch**, each second: are our stores and table still where we left them? What the game
   removed is loaded and bound again.

## 10. Open

- Larger textures with mip chains outside the four families (the game's classes for them carry
  bits in the entry's second word that are not decoded yet: `0x51FB680`, the branch at
  `0x51FB9B0`).
- Showing a replacement at once on what is already drawn: possible only in the runtime's
  descriptor layer, where a view can be made again safely.
- Per-player replacements.
