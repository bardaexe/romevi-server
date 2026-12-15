// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The literal arguments the decoded programs pass to some natives (the last four values pushed
// before each call), counted.
// node lit.mjs NATIVE_A,NATIVE_B [program,program] [out name] [rows]   -> <findings>/<out name>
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
for (const line of readFileSync(NATIVES,'utf8').split(/\r?\n/)) { if(!line||line[0]==='#')continue; const c=line.split('\t'); natives.set(parseInt(c[1],16),c[3]); }
const want=new Set(process.argv[2].split(','));
const only=process.argv[3]?new Set(process.argv[3].split(',')):null;
const byte=(b,o,i)=>((b[o+2+i]^(0x85^(0x11*i&255)))*0x6d)&255;
const u32=(b,o)=>{let v=0;for(let k=0;k<4;k++)v+=byte(b,o,k)*2**(8*k);return v;};
const out={};
for(const f of readdirSync(here+'/progs')){ if(only&&!only.has(f.slice(0,8)))continue; const b=readFileSync(here+'/progs/'+f);
  const code=Number(b.readBigUInt64LE(0xe8)-0x50000000n),len=b.readUInt32LE(0xf8);
  const blob=Number(b.readBigUInt64LE(0xf0)-0x50000000n),blobSize=b.readUInt32LE(0xfc);
  let lits=[];
  for(let o=code;o<code+len;){const op=(b.readUInt16LE(o)*0x3315)&65535,w=widths[op]; if(!w)break;
    if(op===46){lits.push(u32(b,o).toString(16).toUpperCase().padStart(8,'0'));}
    else if(op===52){let off=u32(b,o)&0xffffff; let e=blob+off; let s=''; while(e<b.length&&b[e]>=0x20&&b[e]<0x7f&&s.length<80){s+=String.fromCharCode(b[e]);e++;} lits.push('"'+s+'"');}
    else if(op>=33&&op<=44){lits.push(String(op-33));}
    else if([131,132,398].includes(op)){lits=[];}
    else if(op===139){const n=natives.get(u32(b,o)); if(want.has(n)){const k=lits.slice(-4).join(','); (out[n]??={})[k]=((out[n][k])??0)+1;} lits=[];}
    o+=w; if(op===505)break;}}
mkdirSync(FINDINGS,{recursive:true}); writeFileSync(FINDINGS+'/'+(process.argv[4]??'ui-literals.json'),JSON.stringify(out,null,0));
for(const n in out){console.log('##',n,Object.keys(out[n]).length); for(const [k,c] of Object.entries(out[n]).sort((a,b)=>b[1]-a[1]).slice(0,+(process.argv[5]??25)))console.log(c,k);}
