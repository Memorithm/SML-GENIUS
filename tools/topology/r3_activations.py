#!/usr/bin/env python3
"""Instantané d'activations de l'organe R3 (atlas MSB `sparse_gradient_atlas`).

Usage : python3 tools/topology/r3_activations.py CHECKPOINT CORPUS SORTIE.json

CHECKPOINT : dossier produit par `sml-sparse-gradient-stream-fit --stream-50m-msb`
(`master.f32`, `touched.bit`). CORPUS : dossier SMD-1 (manifeste natif,
`provenance.jsonl.gz`, `data/`). Lit TRAIN pour compter les adresses vues et
DEV seulement pour les coûts ; n'ouvre jamais TEST. Reproduit en numpy le
routage (`route`, `feature_slot`, signes) du code Rust : la reproduction donne
le même DEV que le binaire au 1e-8 près.
"""
import numpy as np, json, sys, os, gzip, collections
R0=sys.argv[1]; SMD=sys.argv[2]; OUT=sys.argv[3]
PAGES=48829; P=1024; M64=np.uint64(0xFFFFFFFFFFFFFFFF)
W=np.fromfile(f'{R0}/master.f32',dtype='<f4').reshape(PAGES,P)
T=np.unpackbits(np.fromfile(f'{R0}/touched.bit',dtype=np.uint8).reshape(PAGES,P//8),axis=1,bitorder='little').astype(bool)
def mix(x):
    x=x.astype(np.uint64)
    with np.errstate(over='ignore'):
        x^=x>>np.uint64(30); x=x*np.uint64(0xbf58476d1ce4e5b9)
        x^=x>>np.uint64(27); x=x*np.uint64(0x94d049bb133111eb)
    return x^(x>>np.uint64(31))
def addr(a,b,h): return (a.astype(np.uint64)<<np.uint64(16))|(b.astype(np.uint64)<<np.uint64(8))|h.astype(np.uint64)
def route(ad): return (mix(ad^np.uint64(0x534d4c2d47524144))%np.uint64(PAGES)).astype(np.int64)
def off(ad): return (mix(ad^np.uint64(0xA11FEB1234))&np.uint64(P-1)).astype(np.int64)
F=np.arange(17)
def signs(a,b):
    s=np.ones((len(a),17),np.float32)
    for k in range(8):
        s[:,1+k]=np.where((a>>k)&1,1,-1); s[:,9+k]=np.where((b>>k)&1,1,-1)
    return s
def head_eval(a,b,h):
    ad=addr(a,b,h); pg=route(ad); o=off(ad)
    slots=(o[:,None]+F[None,:]*59)&(P-1)
    w=W[pg[:,None],slots]; t=T[pg[:,None],slots]
    s=signs(a,b); score=(w*s).sum(1); z=score/4.0
    return pg,o,slots,w,s,t,z
def sigm(z): return 1/(1+np.exp(-np.clip(z,-16,16)))
def decisions(c):
    hs=np.zeros((len(c),8),np.int64); bits=np.zeros((len(c),8),bool); node=np.ones(len(c),np.int64)
    for d in range(8):
        bit=((c>>(7-d))&1).astype(bool); hs[:,d]=node; bits[:,d]=bit; node=2*node+bit
    return hs,bits
# manifest
man=[l.rstrip('\n').split('\t') for l in open(f'{SMD}/native-manifest-064mib.tsv')][1:]
prov={}
with gzip.open(f'{SMD}/provenance.jsonl.gz','rt') as f:
    for l in f:
        j=json.loads(l); prov[j['doc_id']]=(j.get('lang'),j.get('source'),j.get('discipline'))
def load(p): return np.frombuffer(open(f'{SMD}/data/{p}','rb').read(),np.uint8)
out={}
# global weights
tp=T.sum(1); out['global']={'pages':PAGES,'slots':PAGES*P,'touched':int(T.sum()),'pages_touched':int((tp>0).sum()),
 'page_touch_hist':np.histogram(tp,bins=[0,1,64,128,256,384,512,640,768,896,1024,1025])[0].tolist(),
 'saturated':int((np.abs(W)>=3.999).sum()),'w_hist':np.histogram(W[T],bins=np.linspace(-4,4,33))[0].tolist(),'nonzero_untouched':int(((W!=0)&~T).sum())}
# TRAIN address set (triples)
keys=set()
trip=np.zeros(1<<24,bool)
for r in man:
    if r[0]!='TRAIN': continue
    x=load(r[1])
    if len(x)<3: continue
    k=(x[:-2].astype(np.uint32)<<16)|(x[1:-1].astype(np.uint32)<<8)|x[2:]
    trip[k]=True
tk=np.nonzero(trip)[0]; ta=(tk>>16)&255; tb=(tk>>8)&255; tc=tk&255
hs,_=decisions(tc.astype(np.int64))
A=np.unique(addr(np.repeat(ta,8),np.repeat(tb,8),hs.ravel()))
pgA=route(A); oA=off(A)
sl=((pgA[:,None]*P)+((oA[:,None]+F[None,:]*59)&(P-1))).ravel()
cnt=np.bincount(sl,minlength=PAGES*P)
used=cnt[cnt>0]
ctx_pairs=len(np.unique((ta<<8)|tb))
out['train_addresses']={'triples':int(len(tk)),'context_pairs':int(ctx_pairs),'addresses':int(len(A)),'slot_uses':int(len(sl)),'slots_used':int(len(used)),'mean_sharing':float(used.mean()),'share_hist':np.bincount(np.minimum(used,12))[1:].tolist(),'pages_hit':int(len(np.unique(pgA)))}
# DEV sample analysis
dev=[r for r in man if r[0]=='DEV']
depth_loss=np.zeros(8); depth_n=np.zeros(8); head_loss=np.zeros(256); head_n=np.zeros(256); head_absz=np.zeros(256)
cold=0; ncold_bits=0; tot=0; tot_bits=0.0; page_hits=np.zeros(PAGES,np.int64); bylang=collections.defaultdict(lambda:[0.0,0])
for r in dev:
  X=load(r[1]).astype(np.int64)
  lg=prov.get(os.path.basename(r[1])[:-4],(None,None,None))
  for st in range(0,max(len(X)-2,0),131072):
    x=X[st:st+131072+2]
    if len(x)<3: continue
    a=np.repeat(x[:-2],8); b=np.repeat(x[1:-1],8); hs,bits=decisions(x[2:]); h=hs.ravel(); y=bits.ravel()
    pg,o,slots,w,s,t,z=head_eval(a,b,h)
    lp=np.where(y,-np.logaddexp(0,-z),-np.logaddexp(0,z))/np.log(2)
    loss=-lp
    d=np.tile(np.arange(8),len(x)-2)
    np.add.at(depth_loss,d,loss); np.add.at(depth_n,d,1); np.add.at(head_loss,h,loss); np.add.at(head_n,h,1); np.add.at(head_absz,h,np.abs(z))
    c=~t.any(1); cold+=int(c.sum()); ncold_bits+=float(loss[c].sum()); tot+=len(loss); tot_bits+=float(loss.sum())
    np.add.at(page_hits,pg,1)
    bylang[lg[1] or '?'][0]+=float(loss.sum()); bylang[lg[1] or '?'][1]+=len(x)-2
out['dev']={'bytes':int(tot//8),'bpc':tot_bits/(tot/8),'depth_bpc':(depth_loss/np.maximum(depth_n,1)).tolist(),'cold_frac':cold/tot,'cold_bits_frac':ncold_bits/tot_bits,
 'head_loss':(head_loss/np.maximum(head_n,1)).tolist(),'head_n':head_n.tolist(),'head_absz':(head_absz/np.maximum(head_n,1)).tolist(),
 'page_hits_sorted_cum':np.cumsum(np.sort(page_hits)[::-1])[[int(PAGES*q)-1 for q in (0.01,0.1,0.5,1.0)]].tolist(),'pages_unhit':int((page_hits==0).sum()),
 'by_source':sorted([(k,v[0]/max(v[1],1),v[1]) for k,v in bylang.items()],key=lambda x:-x[2])}
# traces
def pick(pred,n=170):
    for r in dev:
        lg=prov.get(os.path.basename(r[1])[:-4],(None,None,None))
        if pred(lg):
            x=load(r[1]); s=bytes(x[:4000]).decode('utf-8','ignore')
            i=s.find('\n\n',200); i=i+2 if i>0 else 0
            seg=s[i:i+n].encode('utf-8')[:n]; return seg,lg
traces=[]
for label,pred in [('Français',lambda l:l[0]=='fr'),('English',lambda l:l[0]=='en'),('Code Python',lambda l:l[1]=='code-python')]:
    got=pick(pred)
    if not got: continue
    seg,lg=got; x=np.frombuffer(seg,np.uint8).astype(np.int64)
    steps=[]
    for t_ in range(2,len(x)):
        a=np.full(255,x[t_-2]); b=np.full(255,x[t_-1]); h=np.arange(1,256)
        pg,o,slots,w,s,tt,z=head_eval(a,b,h); p1=sigm(z)
        # byte distribution via tree
        lp=np.zeros(256)
        for byte in range(256):
            node=1; v=0.0
            for d in range(8):
                bit=(byte>>(7-d))&1; q=p1[node-1]; v+=np.log2(q if bit else 1-q); node=2*node+bit
            lp[byte]=v
        c=x[t_]; top=np.argsort(-lp)[:5]
        path=[]; node=1
        for d in range(8):
            bit=(c>>(7-d))&1; i=node-1
            path.append({'h':int(node),'pg':int(pg[i]),'o':int(o[i]),'z':round(float(z[i]),3),'p':round(float(p1[i]),4),'bit':int(bit),
                         'contrib':[round(float(v),3) for v in (w[i]*s[i])],'touched':int(tt[i].sum())})
            node=2*node+bit
        steps.append({'c':int(c),'bits':round(float(-lp[c]),3),'top':[[int(k),round(float(2**lp[k]),4)] for k in top],'p1':[round(float(v),3) for v in p1],'path':path})
    traces.append({'label':label,'source':lg[1],'bytes':x.tolist(),'steps':steps})
out['traces']=traces
json.dump(out,open(OUT,'w'),separators=(',',':'))
print(json.dumps({k:out[k] for k in ('global','train_addresses')})); print('DEV bpc',out['dev']['bpc'],'cold',out['dev']['cold_frac'],out['dev']['depth_bpc'])
