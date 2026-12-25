/* Instantané d'activations (aujourd'hui : organe R3, atlas MSB). */
window.initR3=function(){
const T=window.TOPO,{$,esc,fr,md,ghA}=window.TOPO_UI;
const snap=(T.snapshots||[]).find(s=>s.traces)||null;
if(!snap){$('r3root').hidden=true;$('snapHead').innerHTML='<p class="sub">Aucun instantané d\'activations dans <code>tools/topology/snapshots/</code>.</p>';return;}
const p=snap.provenance||{};
$('snapHead').innerHTML=`<h2>${esc(snap.title)}</h2><p class="sub">Mesuré le ${esc(p.measured_at||'?')} sur <code>${esc(p.sml_commit||'?')}</code>. ${esc(p.checkpoint||'')} Corpus : ${esc(p.corpus||'')}. Fichier : ${ghA(snap.file)}.</p>`+(snap.changed_sources&&snap.changed_sources.length?`<div class="banner">⚠ Le code mesuré a changé depuis cet instantané (${snap.changed_sources.map(x=>ghA(x)).join(', ')}) : les chiffres décrivent l'ancienne version. ${md(p.refresh||'')}</div>`:`<p class="ok" style="font-size:14px">✓ Les fichiers source mesurés n'ont pas changé depuis l'instantané.</p>`);
/* ---------- R3 ---------- */
let M=snap,tr=0,pos=0,sel=0;
const lerp=(a,b,t)=>Math.round(a+(b-a)*t);
function pcol(p){// 0→blue, .5→grey, 1→orange
 const A=[94,200,229],B=[110,90,120],Z=[255,159,90];const t=p<.5?p*2:(p-.5)*2;const[x,y]=p<.5?[A,B]:[B,Z];return`rgb(${lerp(x[0],y[0],t)},${lerp(x[1],y[1],t)},${lerp(x[2],y[2],t)})`;}
function heat(b){const t=Math.min(b/8,1);return`rgba(255,${lerp(220,77,t)},${lerp(230,109,t)},${.08+t*.62})`;}
function bch(c){return c===10?'↵':c===32?'␣':c>32&&c<127?String.fromCharCode(c):'0x'+c.toString(16).padStart(2,'0');}
function decodeAt(bs,i){const c=bs[i];if(c<128)return null;if((c&0xC0)===0x80)return'';let n=c>=0xF0?4:c>=0xE0?3:2;try{return new TextDecoder('utf-8',{fatal:true}).decode(new Uint8Array(bs.slice(i,i+n)));}catch(e){return'?';}}
function renderText(){const T=M.traces[tr];const bs=T.bytes;let h='';
 for(let i=0;i<bs.length;i++){const c=bs[i];let ch=c===10?'↵\n':c<128?String.fromCharCode(c):decodeAt(bs,i);if(ch===''){ch='';}
  if(i<2){h+=`<span class="mute">${esc(ch||'·')}</span>`;continue;}const st=T.steps[i-2];
  h+=`<span data-i="${i-2}" style="background:${heat(st.bits)}" title="${fr(st.bits,2)} bits">${esc(ch===''?'◦':ch)}</span>`;}
 $('txt').innerHTML=h;}
function setPos(p){const T=M.traces[tr];pos=Math.max(0,Math.min(T.steps.length-1,p));sel=0;
 document.querySelectorAll('#txt span.cur').forEach(s=>s.classList.remove('cur'));const sp=document.querySelector(`#txt span[data-i="${pos}"]`);if(sp)sp.classList.add('cur');
 const st=T.steps[pos];$('pos').textContent=`octet ${pos+3} / ${T.bytes.length} · ${fr(st.bits,2)} bits`;drawR3();}
function drawR3(){
 const T=M.traces[tr],st=T.steps[pos],a=T.bytes[pos],b=T.bytes[pos+1],c=st.c,hd=st.path[sel];
 let h=`<defs><marker id="r3a" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path d="M0,0L10,5L0,10z" fill="#8f7aa8"/></marker></defs>`;
 const lab=(x,y,t,s=12,f='#bfaec8',an='start',w=400)=>`<text x="${x}" y="${y}" fill="${f}" font-size="${s}" text-anchor="${an}" font-weight="${w}">${esc(t)}</text>`;
 // context
 h+=lab(20,24,'Contexte',13,'#f6eff8','start',600);
 [[a,'octet t−2',60],[b,'octet t−1',150]].forEach(([v,t,y])=>{h+=`<rect x="20" y="${y}" width="90" height="62" rx="8" fill="#241629" stroke="#5ec8e5"/>`+lab(65,y+30,bch(v),20,'#f6eff8','middle',600)+lab(65,y+50,t,11,'#bfaec8','middle');});
 h+=lab(20,262,'+ état, mémoire :',12,'#ff8fa3')+lab(20,278,'aucun',12,'#ff8fa3');
 h+=`<rect x="20" y="290" width="90" height="40" rx="8" fill="none" stroke="#ff4d6d" stroke-dasharray="5 4"/>`+lab(65,315,'absent',12,'#ff8fa3','middle');
 // features
 h+=lab(150,24,'17 entrées × poids (tête choisie)',13,'#f6eff8','start',600);
 const names=['biais',...[0,1,2,3,4,5,6,7].map(k=>'a'+k),...[0,1,2,3,4,5,6,7].map(k=>'b'+k)];
 const mx=Math.max(.05,...hd.contrib.map(Math.abs));
 hd.contrib.forEach((v,i)=>{const y=44+i*25,sg=i==0?1:i<9?((a>>(i-1))&1?1:-1):((b>>(i-9))&1?1:-1);
  h+=lab(150,y+12,names[i],11)+`<circle cx="196" cy="${y+8}" r="6" fill="${sg>0?'#f6eff8':'#3a2840'}" stroke="#bfaec8"/>`;
  const w=Math.abs(v)/mx*90;h+=`<rect x="${v>=0?260:260-w}" y="${y+2}" width="${Math.max(w,1)}" height="12" fill="${v>=0?'#ff9f5a':'#5ec8e5'}" rx="2"/>`;});
 h+=`<line x1="260" x2="260" y1="40" y2="470" stroke="#3a2840"/>`+lab(150,488,'signe ±1, barre = poids × signe',11)+lab(150,504,`somme ${fr(hd.z*4,2)} → z = ${fr(hd.z,2)}`,11,'#f6eff8');
 // router + pages
 h+=lab(390,24,'Routage par hachage',13,'#f6eff8','start',600);
 h+=`<rect x="390" y="44" width="170" height="54" rx="8" fill="#241629" stroke="#ff4d6d" stroke-dasharray="5 4"/>`+lab(475,66,'hash(a, b, nœud)',12,'#f6eff8','middle')+lab(475,86,'mod 48 829 pages',11,'#bfaec8','middle');
 h+=lab(390,124,'Pages des 8 décisions',12);
 st.path.forEach((p,i)=>{const y=134+i*36;const on=i===sel;h+=`<g class="pg" data-s="${i}" style="cursor:pointer"><rect x="390" y="${y}" width="170" height="30" rx="6" fill="${on?'#3b2645':'#241629'}" stroke="${on?'#ff8fa3':'#3a2840'}"/>`+lab(400,y+19,`p.${p.pg}`,12,'#f6eff8')+lab(552,y+19,`${p.touched}/17 appris`,11,p.touched?'#bfaec8':'#ff8fa3','end')+'</g>';});
 h+=lab(390,438,'Les 17 poids d\'une tête bougent ensemble :',11,'#ff8fa3')+lab(390,454,'leurs signes sont fixés par (a, b).',11,'#ff8fa3');
 // tree
 const tx=600,tw=380,ty=40,th=440;h+=lab(tx,24,'Arbre MSB : 255 têtes, p(bit = 1)',13,'#f6eff8','start',600);
 const P=st.p1;const pt=(node)=>{const d=Math.floor(Math.log2(node)),i=node-(1<<d);return[tx+10+d*(tw-20)/7,ty+(i+.5)/(1<<d)*th];};
 let lines='',dots='';for(let n=2;n<256;n++){const[x1,y1]=pt(n>>1),[x2,y2]=pt(n);lines+=`M${x1},${y1}L${x2},${y2}`;}
 h+=`<path d="${lines}" stroke="#2e2036" stroke-width=".6" fill="none"/>`;
 for(let n=1;n<256;n++){const[x,y]=pt(n),d=Math.floor(Math.log2(n));dots+=`<circle cx="${x}" cy="${y}" r="${[7,6,5,4,3,2.2,1.8,1.5][d]}" fill="${pcol(P[n-1])}"/>`;}
 h+=dots;let pp='';st.path.forEach((p,i)=>{const[x,y]=pt(p.h);pp+=(i?'L':'M')+x+','+y;});const lastN=2*st.path[7].h+st.path[7].bit;
 h+=`<path d="${pp}" stroke="#ff8fa3" stroke-width="2.4" fill="none"/>`;
 st.path.forEach((p,i)=>{const[x,y]=pt(p.h);h+=`<circle class="pg" data-s="${i}" cx="${x}" cy="${y}" r="${i===sel?9:6}" fill="none" stroke="${i===sel?'#fff':'#ff8fa3'}" stroke-width="2" style="cursor:pointer"/>`;});
 for(let d=0;d<8;d++)h+=lab(tx+10+d*(tw-20)/7,ty+th+16,'bit '+(7-d),10,'#bfaec8','middle');
 // output
 const ox=1010;h+=lab(ox,24,'Sortie : 256 octets',13,'#f6eff8','start',600);
 st.top.forEach(([k,p],i)=>{const y=50+i*34,w=p*150;h+=`<rect x="${ox}" y="${y}" width="${Math.max(w,1)}" height="22" rx="3" fill="${k===c?'#ff8fa3':'#8f7aa8'}"/>`+lab(ox+4,y+16,bch(k),13,'#140b18','start',600)+lab(ox+170,y+16,fr(100*p,1)+' %',12,'#f6eff8','end');});
 const inTop=st.top.some(([k])=>k===c);
 h+=lab(ox,236,'Octet réel',12)+`<rect x="${ox}" y="244" width="170" height="40" rx="8" fill="#241629" stroke="#ff8fa3"/>`+lab(ox+12,270,bch(c),16,'#f6eff8','start',600)+lab(ox+160,270,`${fr(st.bits,2)} bits`,12,'#ff8fa3','end');
 h+=lab(ox,306,inTop?'dans le top 5':'hors du top 5',12,inTop?'#5ec8e5':'#ff8fa3');
 h+=lab(ox,340,'Couleur des têtes',12)+`<rect x="${ox}" y="350" width="170" height="10" fill="url(#pg)"/>`+lab(ox,376,'bit 0',11)+lab(ox+170,376,'bit 1',11,'#bfaec8','end');
 h=h.replace('</defs>',`<linearGradient id="pg"><stop offset="0" stop-color="${pcol(0)}"/><stop offset=".5" stop-color="${pcol(.5)}"/><stop offset="1" stop-color="${pcol(1)}"/></linearGradient></defs>`);
 h+=`<path d="M112,${120} L148,${120}" stroke="#8f7aa8" marker-end="url(#r3a)"/><path d="M360,70 L386,70" stroke="#8f7aa8" marker-end="url(#r3a)"/><path d="M562,250 L596,250" stroke="#8f7aa8" marker-end="url(#r3a)"/><path d="M982,150 L1006,150" stroke="#8f7aa8" marker-end="url(#r3a)"/>`;
 $('r3svg').innerHTML=h;
 const hl=st.path[sel];$('headinfo').innerHTML=`<h3>Décision ${sel+1} sur 8 : bit ${7-sel}, nœud ${hl.h}</h3><p>Page ${hl.pg}, décalage ${hl.o}. Score z = ${fr(hl.z,3)}, p(bit = 1) = ${fr(hl.p,3)}, bit réel ${hl.bit}. ${hl.touched}/17 poids ont déjà été mis à jour par l'entraînement.</p><p class="k">Contexte « ${esc(bch(a))}${esc(bch(b))} » → octet « ${esc(bch(c))} ». Cliquez un cercle de l'arbre ou une page pour changer de décision.</p>`;
}
function r3Static(){
 const g=M.global,ta=M.train_addresses,dv=M.dev;
 const F=[[fr(g.slots),'slots adressables (50M)'],[fr(100*g.touched/g.slots,1)+' %','des slots modifiés par l\'entraînement ; '+fr(100-100*g.touched/g.slots,1)+' % dormants',1],[fr(ta.context_pairs)+' / 65 536','paires d\'octets (a, b) vues en TRAIN',1],[fr(ta.addresses),'adresses (a, b, nœud) apprises'],[fr(dv.bpc,4),'bits/octet DEV (F32)'],[fr(100*dv.cold_frac,2)+' %','des décisions DEV tombent sur des poids jamais appris',1]];
 $('r3figs').innerHTML=F.map(f=>`<div class="${f[2]?'hot':''}"><b>${esc(f[0])}</b><span>${esc(f[1])}</span></div>`).join('');
 const mx=Math.max(...dv.depth_bpc);$('depth').innerHTML=dv.depth_bpc.map((v,i)=>`<div><span>bit ${7-i}${i==0?' (fort)':i==7?' (faible)':''}</span><span class="b ${v>=.6?'hot':''}" style="width:${100*v/mx}%"></span><span>${fr(v,3)}</span></div>`).join('');
 $('depthnote').textContent=`Somme = ${fr(dv.depth_bpc.reduce((a,b)=>a+b,0),3)} bits/octet. Le bit 7 (ASCII ou non) ne coûte presque rien ; les bits 4 à 2, qui séparent les lettres entre elles, coûtent le plus.`;
 const src=dv.by_source.slice(0,12),sm=Math.max(...src.map(s=>s[1]));
 $('bysrc').innerHTML=src.map(s=>`<div><span title="${esc(s[0])}">${esc(s[0])}</span><span class="b ${s[1]>=4?'hot':''}" style="width:${100*s[1]/sm}%"></span><span>${fr(s[1],2)}</span></div>`).join('');
 $('r3notes').innerHTML=[
  `Sur 50 millions de slots, ${fr(g.touched)} ont été modifiés (${fr(100*g.touched/g.slots,1)} %). La capacité n'est pas le facteur limitant : le contexte l'est.`,
  `Seules ${fr(ta.context_pairs)} des 65 536 paires d'octets apparaissent dans les 64 Mio de TRAIN. Toute la connaissance tient dans ${fr(ta.addresses)} adresses (a, b, nœud).`,
  `Chaque adresse a ses propres 17 slots, et les signes de ses entrées sont fixés par (a, b) : les 17 poids reçoivent la même mise à jour au signe près et se comportent comme un seul. Le partage de slots entre adresses (${fr(ta.mean_sharing,2)} adresse par slot en moyenne) est la seule interaction.`,
  `${fr(100*dv.cold_frac,2)} % des décisions DEV lisent des poids jamais entraînés et prédisent 50/50 : c'est la trace directe des paires absentes du TRAIN.`,
  `Le run local reproduit le run Dell R0 au bit près (DEV ${fr(dv.bpc,4)}, ${fr(g.touched)} slots appris).`].map(t=>`<li>${t}</li>`).join('');
}
function initR3inner(){
 $('trSel').innerHTML=M.traces.map((t,i)=>`<option value="${i}">${esc(t.label)} (${esc(t.source||'')})</option>`).join('');
 $('trSel').onchange=e=>{tr=+e.target.value;renderText();setPos(0);};
 $('prev').onclick=()=>setPos(pos-1);$('next').onclick=()=>setPos(pos+1);
 $('txt').onclick=e=>{const s=e.target.closest('span[data-i]');if(s)setPos(+s.dataset.i);};
 $('r3svg').onclick=e=>{const g=e.target.closest('.pg');if(g){sel=+g.dataset.s;drawR3();}};
 document.addEventListener('keydown',e=>{if($('v-r3').hidden||e.target.matches('input,select'))return;if(e.key==='ArrowRight')setPos(pos+1);if(e.key==='ArrowLeft')setPos(pos-1);});
 r3Static();renderText();
 // start at a costly byte
 const st=M.traces[0].steps;let best=0;st.forEach((s,i)=>{if(i>10&&i<60&&s.bits>st[best].bits)best=i;});setPos(best||0);
}

initR3inner();
};
