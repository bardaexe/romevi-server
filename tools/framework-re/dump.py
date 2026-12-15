# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

# Decompile every function of one binary into <out>/funcs.c, with string refs, in address order.
import sys, os, json
import idapro
binary, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
idapro.open_database(binary, True)
import idautils, idaapi, ida_funcs, ida_hexrays, idc, ida_bytes, ida_nalt
ida_hexrays.init_hexrays_plugin()
strs = {}
for s in idautils.Strings():
    strs[s.ea] = str(s)
funcs = list(idautils.Functions())
index = []
with open(os.path.join(out, 'funcs.c'), 'w', encoding='utf-8') as f:
    for i, ea in enumerate(funcs):
        fn = ida_funcs.get_func(ea); name = idc.get_func_name(ea); size = fn.end_ea - fn.start_ea
        refs = set()
        for item in idautils.FuncItems(ea):
            for x in idautils.DataRefsFrom(item):
                if x in strs: refs.add(strs[x][:160])
        try:
            code = str(ida_hexrays.decompile(ea))
        except Exception as e:
            code = f'// decompile failed: {e}'
        f.write(f'\n//==== {ea:#x} {name} size={size}\n')
        for r in sorted(refs): f.write(f'//STR {r!r}\n')
        f.write(code + '\n')
        index.append({'ea': ea, 'name': name, 'size': size, 'strs': sorted(refs)})
        if i % 500 == 0: print(i, len(funcs), flush=True)
json.dump(index, open(os.path.join(out, 'index.json'), 'w'))
idapro.close_database(False)
print('done', len(funcs))
