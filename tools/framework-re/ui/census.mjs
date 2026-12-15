// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// Which decoded game program calls which native, and how often: one line per native with its
// total, the number of programs and the six programs that call it most.
// node census.mjs   -> <findings>/ui-census.tsv
// Reads the decoded programs under $ROMEVI_DUMPS (D:/romevi-dumps) and the opcode widths of
// native-research; prints to the screen and writes only under $ROMEVI_DUMPS/findings. Nothing it
// reads or writes belongs in this repository (docs/design/GAME-UI.md has the facts it showed).
import { fileURLToPath } from 'node:url';
const DUMPS = process.env.ROMEVI_DUMPS ?? 'D:/romevi-dumps';
const RESEARCH = process.env.ROMEVI_NATIVE_RESEARCH ?? 'C:/Project Americas/native-research';
const NATIVES = fileURLToPath(new URL('../../../crates/romevi-session/data/natives.tsv', import.meta.url));
const FINDINGS = DUMPS + '/findings';
import { readFileSync, readdirSync, writeFileSync, mkdirSync } from 'node:fs';
const here=DUMPS+'/scriptwork';
const widths=JSON.parse(readFileSync(RESEARCH+'/opcode-lengths.json','utf8')).widths;
const natives=new Map();
for (const line of readFileSync(NATIVES,'utf8').split(/\r?\n/)) { if(!line||line[0]==='#')continue; const c=line.split('\t'); natives.set(parseInt(c[1],16),c[2]+'.'+c[3]); }
const byte=(b,o,i)=>((b[o+2+i]^(0x85^(0x11*i&255)))*0x6d)&255;
const u32=(b,o)=>{let v=0;for(let k=0;k<4;k++)v+=byte(b,o,k)*2**(8*k);return v;};
const cnt=new Map(), progs=new Map();
for(const f of readdirSync(here+'/progs')){const b=readFileSync(here+'/progs/'+f);
  const code=Number(b.readBigUInt64LE(0xe8)-0x50000000n),len=b.readUInt32LE(0xf8);
  for(let o=code;o<code+len;){const op=(b.readUInt16LE(o)*0x3315)&65535,w=widths[op]; if(!w)break;
    if(op===139){const n=natives.get(u32(b,o))??('?'+u32(b,o).toString(16)); cnt.set(n,(cnt.get(n)??0)+1); if(!progs.has(n))progs.set(n,new Map()); const m=progs.get(n); m.set(f.slice(0,8),(m.get(f.slice(0,8))??0)+1);}
    o+=w; if(op===505)break;}}
mkdirSync(FINDINGS,{recursive:true}); writeFileSync(FINDINGS+'/ui-census.tsv',[...cnt].sort((a,b)=>a[0]<b[0]?-1:1).map(([n,c])=>{const m=[...progs.get(n)].sort((a,b)=>b[1]-a[1]);return n+'\t'+c+'\t'+m.length+'\t'+m.slice(0,6).map(x=>x[0]+':'+x[1]).join(' ')}).join('\n'));
