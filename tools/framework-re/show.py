# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

# Print functions compactly: no declarations, no address comments, no logging boilerplate.
import re,sys
sys.stdout.reconfigure(encoding='utf-8')
t=open('client/funcs.c',encoding='utf-8',errors='replace').read()
blocks={m.group(1).lower():b for b in re.split(r'\n(?=//==== )',t) if (m:=re.match(r'//==== (0x[0-9a-f]+)',b))}
for ea in sys.argv[1:]:
    b=blocks.get(ea.lower(),'missing '+ea)
    out=[]
    for line in b.split('\n'):
        line=re.sub(r' ?/\*0x[0-9a-f]+\*/','',line)
        if re.match(r'^\s+[\w\s\*\[\]:]+; // ',line) or re.match(r'^\s+[\w ]+\*?\s*\w+(\[\d+\])?;\s*$',line) and not '=' in line: continue
        if not line.strip(): continue
        if '//STR' in line: line=line[:140]
        out.append(line)
    print('\n'.join(out))
