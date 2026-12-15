// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// The UI data model: for each script struct a program describes to the UI (_REGISTER_TYPE and
// _REGISTER_TYPE_FIELD), its type hash and each field's name hash, offset and boxed type.
// node types.mjs <out name> <program> [program...]   -> <findings>/<out name>
// Reads the decoded programs under $ROMEVI_DUMPS (D:/romevi-dumps) and the opcode widths of
// native-research; prints to the screen and writes only under $ROMEVI_DUMPS/findings. Nothing it
// reads or writes belongs in this repository (docs/design/GAME-UI.md has the facts it showed).
import { fileURLToPath } from 'node:url';
const DUMPS = process.env.ROMEVI_DUMPS ?? 'D:/romevi-dumps';
const RESEARCH = process.env.ROMEVI_NATIVE_RESEARCH ?? 'C:/Project Americas/native-research';
const NATIVES = fileURLToPath(new URL('../../../crates/romevi-session/data/natives.tsv', import.meta.url));
const FINDINGS = DUMPS + '/findings';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
const here=DUMPS+'/scriptwork';
const table=readFileSync(here+'/opcode_table.rs','utf8'); const specs=[];
for (const m of table.matchAll(/row\((\d+), "([a-z_0-9]+)", &\[([^\]]*)\]/g)) { specs[+m[1]]={name:m[2],fields:[...m[3].matchAll(/Field\("([a-z_0-9]+)", (\w+)\)/g)].map(f=>[f[1],f[2]])}; }
const SIZE={U8:1,S8:1,U16:2,S16:2,U24:3,U32:4,S32:4,F32:4,U64:8};
const widths=JSON.parse(readFileSync(RESEARCH+'/opcode-lengths.json','utf8')).widths;
const natives=new Map();
for (const line of readFileSync(NATIVES,'utf8').split(/\r?\n/)) { if(!line||line[0]==='#')continue; const c=line.split('\t'); natives.set(parseInt(c[1],16),c[3]); }
const byte=(b,o,i)=>((b[o+2+i]^(0x85^(0x11*i&255)))*0x6d)&255;
function ops(b,o,op){const out={};let i=0;for(const [n,t] of specs[op].fields){let v=0;for(let k=0;k<SIZE[t];k++)v+=byte(b,o,i+k)*2**(8*k);i+=SIZE[t];out[n]=v;}return out;}
const res=[];
for(const p of process.argv.slice(3)){const b=readFileSync(here+'/progs/'+p+'.bin');
  const code=Number(b.readBigUInt64LE(0xe8)-0x50000000n),len=b.readUInt32LE(0xf8);
  let fns=[],cur=null;
  for(let o=code;o<code+len;){const op=(b.readUInt16LE(o)*0x3315)&65535,w=widths[op]; if(!w)break; const nm=specs[op]?.name??'';
    if([131,132,398].includes(op)){cur={at:o-code,lits:[],fields:[],reg:false,last:null,off:null,bt:null};fns.push(cur);}
    else if(cur){
      if(op===46){const v=ops(b,o,op); cur.last=Object.values(v)[0]>>>0; cur.lits.push(cur.last);}
      else if(nm==='offset_o8'){cur.off=ops(b,o,op).offset;}
      else if(nm==='box_builtin'){cur.bt=ops(b,o,op).type;}
      else if(nm==='push_type'){cur.pt=ops(b,o,op).type>>>0;}
      else if(op===139){const n=natives.get(Object.values(ops(b,o,op))[0]); if(n==='_REGISTER_TYPE_FIELD'){ if(!cur.fields.length||cur.fields.at(-1).h!==cur.last) cur.fields.push({h:cur.last,off:cur.off,t:cur.bt}); } else if(n==='_REGISTER_TYPE')cur.reg=true; }
    }
    o+=w; if(op===505)break;}
  for(let i=0;i<fns.length;i++){const f=fns[i]; if(!f.fields.length)continue;
    let th=null; if(i>=2&&fns[i-1].reg&&fns[i-2].lits.length)th=fns[i-2].lits.at(-1);
    res.push({prog:p,at:f.at.toString(16),type:th==null?null:th.toString(16).toUpperCase().padStart(8,'0'),fields:f.fields.filter(x=>x.h!=null).map(x=>({h:x.h.toString(16).toUpperCase().padStart(8,'0'),off:x.off,t:x.t}))});}
}
mkdirSync(FINDINGS,{recursive:true}); writeFileSync(FINDINGS+'/'+process.argv[2],JSON.stringify(res));
console.log('types',res.length,'fields',res.reduce((a,r)=>a+r.fields.length,0),'named-type',res.filter(r=>r.type).length);
