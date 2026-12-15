# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

# show.py without logging boilerplate.
import re,sys,subprocess
out=subprocess.run([sys.executable,'-I','show.py',*sys.argv[1:]],capture_output=True,text=True,encoding='utf-8').stdout
skip=re.compile(r'sub_180225510|off_1807F[0-9A-F]+ \+ 48|byte_1807F[0-9A-F]+ - 1 < 2|sub_1802BFB90|sub_180224110|^\s*[{}]\s*$|\*off_1807F1E50 <=|= &unk_18077|= &unk_18078|^\s*v\d+ = 1;$|^\s*v\d+ = [0-9];$|_QWORD \*\)&v\d+\[\d+\] = &unk|LOBYTE\(v\d+\) = \d;$|_InterlockedCompareExchange8|WakeByAddressSingle|sub_1802C3020|byte_1807F[0-9A-F]+ = 1;|2 \* \*v\d+')
sys.stdout.reconfigure(encoding='utf-8')
print('\n'.join(l for l in out.split('\n') if not skip.search(l)))
