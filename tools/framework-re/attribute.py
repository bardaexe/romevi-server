# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

# Attribute each decompiled function to the Rust source files whose panic Locations it references.
import re, struct, sys, collections, json
dll = open(sys.argv[1], 'rb').read(); funcs = sys.argv[2]
pe = struct.unpack_from('<I', dll, 0x3c)[0]; n = struct.unpack_from('<H', dll, pe+6)[0]; so = struct.unpack_from('<H', dll, pe+20)[0]
base = struct.unpack_from('<Q', dll, pe+24+24)[0]; secs = []
for i in range(n):
    o = pe+24+so+i*40; vs, va, rs, ro = struct.unpack_from('<IIII', dll, o+8); secs.append((va, max(vs, rs), ro))
def off(ea):
    r = ea - base
    for va, vs, ro in secs:
        if va <= r < va+vs: return r-va+ro
def location(ea):
    o = off(ea)
    if o is None or o+24 > len(dll): return None
    ptr, ln = struct.unpack_from('<QQ', dll, o)
    if not (8 < ln < 200): return None
    so_ = off(ptr)
    if so_ is None: return None
    s = dll[so_:so_+ln]
    try: s = s.decode()
    except: return None
    if s.endswith('.rs') and ('crates' in s or 'adapters' in s) and '.cargo' not in s and 'rustc' not in s:
        return s.replace('\\\\', '/').replace('\\', '/')
t = open(funcs, encoding='utf-8', errors='replace').read()
out = collections.defaultdict(list)
for b in re.split(r'\n(?=//==== )', t):
    m = re.match(r'//==== (0x[0-9a-f]+) (\S+) size=(\d+)', b)
    if not m: continue
    files = {location(int(x, 16)) for x in re.findall(r'(?:off|unk|stru)_([0-9A-F]{9,})', b)} - {None}
    for f in files: out[f].append((m.group(1), int(m.group(3))))
json.dump(out, open(sys.argv[3], 'w'), indent=0)
for f, l in sorted(out.items(), key=lambda x: x[0]): print(f'{sum(s for _, s in l):>8} {len(l):>4} {f}')
