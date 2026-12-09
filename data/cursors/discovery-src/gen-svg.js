// Writes the Discovery (Dart, Aurora) cursor SVG sources. Usage: node gen-svg.js OUTDIR
const fs=require('fs'),path=require('path');const out=process.argv[2];fs.mkdirSync(out,{recursive:true});
const o={d:'M4 3 L27 12 L16 16 L12 27 Z',fill:'grad',edge:'#0F1626',ew:1.7,lo:'#0F1626',li:'grad',acc:'#A8E4F2'};
const LOGO=['#86DCCB','#BFD2FF','#B3A4E8'];
function paint(inner){
 const G='url(#g)',f=v=>v==='grad'?G:v,st=LOGO.map((c,i,a)=>`<stop offset="${i/(a.length-1)}" stop-color="${c}"/>`).join('');
 const shape=(d,ew=o.ew)=>`<path d="${d}" fill="${f(o.fill)}" stroke="${f(o.edge)}" stroke-width="${ew}" stroke-linejoin="round"/>`;
 const lw=Math.max(1.4,o.ew);
 const lo=(d,w)=>`<path d="${d}" fill="none" stroke="${f(o.lo)}" stroke-width="${w+2*lw}" stroke-linecap="round" stroke-linejoin="round"/>`;
 const li=(d,w,c)=>`<path d="${d}" fill="none" stroke="${c||f(o.li)}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`;
 const line=(d,w,c)=>lo(d,w)+li(d,w,c);
 const dot=(x,y,r)=>`<circle cx="${x}" cy="${y}" r="${r}" fill="${o.acc}" stroke="${o.lo}" stroke-width="1.3"/>`;
 return `<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="4" y1="3" x2="27" y2="27">${st}</linearGradient></defs>`+inner({shape,line,lo,li,dot})+`</svg>\n`;
}
const RING='M24.2 12.2 A9 9 0 1 1 19.8 7.8';
const orbit=(k,a)=>`<g transform="rotate(${a} 16 16)">${k.line(RING,2.2)}${k.dot(22.4,9.6,2.3)}<circle cx="16" cy="16" r="3.2" fill="${o.acc}"/></g>`;
const head=(k,x,y,a,s)=>`<g transform="translate(${x} ${y}) rotate(${a-225}) scale(${s}) translate(-4 -3)">${k.shape(o.d,o.ew/s*.8)}</g>`;
const small=(k,s)=>`<g transform="translate(4 3) scale(${s}) translate(-4 -3)">${k.shape(o.d)}</g>`;
const dbl=(k,x1,y1,x2,y2,a)=>k.lo(`M${x1} ${y1} L${x2} ${y2}`,2.2)+head(k,...a[0])+head(k,...a[1])+k.li(`M${x1} ${y1} L${x2} ${y2}`,2.2);
const NO='M7 16 A9 9 0 1 0 25 16 A9 9 0 1 0 7 16 M9.8 9.8 L22.2 22.2';
const S={
 default:[[4,3],k=>k.shape(o.d)],
 text:[[16,16],k=>k.line('M11 5 Q16 5 16 8 Q16 5 21 5 M16 8 V24 M11 27 Q16 27 16 24 Q16 27 21 27',1.9)],
 link:[[4,3],k=>small(k,.74)+k.line('M13 26 A13 13 0 0 0 26 13',1.4,o.acc)+k.dot(22.2,22.2,3)],
 ew:[[16,16],k=>dbl(k,10,16,22,16,[[3,16,180,.5],[29,16,0,.5]])],
 ns:[[16,16],k=>dbl(k,16,10,16,22,[[16,3,270,.5],[16,29,90,.5]])],
 nwse:[[16,16],k=>dbl(k,10,10,22,22,[[5,5,225,.5],[27,27,45,.5]])],
 nesw:[[16,16],k=>dbl(k,22,10,10,22,[[27,5,315,.5],[5,27,135,.5]])],
 move:[[16,16],k=>[[16,2.5,270],[16,29.5,90],[2.5,16,180],[29.5,16,0]].map(([x,y,a])=>head(k,x,y,a,.4)).join('')+k.dot(16,16,2.8)],
 no:[[16,16],k=>`<path d="${NO}" fill="none" stroke="#0F1626" stroke-width="5.4" stroke-linecap="round"/><path d="${NO}" fill="none" stroke="#FFA09A" stroke-width="2.4" stroke-linecap="round"/>`],
 crosshair:[[16,16],k=>k.line('M16 4 V12 M16 20 V28 M4 16 H12 M20 16 H28',1.8)+k.dot(16,16,1.8)],
 grab:[[16,16],k=>k.line('M16 7 A9 9 0 1 0 16.01 7',2)+k.dot(16,16,3)],
 grabbing:[[16,16],k=>k.line('M16 10 A6 6 0 1 0 16.01 10',2.4)+k.dot(16,16,3.2)],
 help:[[4,3],k=>small(k,.74)+k.line('M20 18.5 Q20 15.5 23 15.5 Q26 15.5 26 18 Q26 20 23.5 21 V22.5',1.8)+k.dot(23.5,26.5,1.6)],
 copy:[[4,3],k=>small(k,.74)+k.line('M23.5 18.5 V27.5 M19 23 H28',1.9,o.acc)],
};
for(const[n,[hs,fn]]of Object.entries(S)) fs.writeFileSync(path.join(out,n+'.svg'),paint(fn));
for(let i=0;i<24;i++){const a=i*15,p=String(i).padStart(2,'0');
 fs.writeFileSync(path.join(out,`wait-${p}.svg`),paint(k=>orbit(k,a)));
 fs.writeFileSync(path.join(out,`progress-${p}.svg`),paint(k=>small(k,.7)+`<g transform="translate(23.5 23.5) scale(.5) translate(-16 -16)">${orbit(k,a)}</g>`));}
const hs=Object.entries(S).map(([n,[h]])=>`${n} ${h[0]} ${h[1]}`).concat(['wait 16 16','progress 4 3']);
fs.writeFileSync(path.join(out,'..','hotspots.txt'),'# name x y (on the 32 px grid)\n'+hs.join('\n')+'\n');
