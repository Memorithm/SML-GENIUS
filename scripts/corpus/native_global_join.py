#!/usr/bin/env python3
"""Orchestrate the pinned exact global preparation join, never admit roles.

This consumes an independently pinned native_candidate_catalog receipt.
Each expensive stage is guarded by exact source counts and explicit budgets.
"""
import argparse,hashlib,json,os,re,shutil,subprocess,sys,tempfile
from pathlib import Path
import native_candidate_catalog as n

HEADER=b'left_document_sha256\tright_document_sha256\n'
GIB=1<<30
MAX_SPOOL=256*GIB
MAX_PART=512<<20
MAX_VISITS=100_000_000

def doc_key(s):return n.H(b'SML_CORPUS_INDEX_KEY_V1\0\0'+s.encode())

def check_binary(p,pin):
    n.need(n.hash_regular(p,1<<30,False)[0]==n.pin(pin),'native binary identity')

def read_bound_catalog(catalog,pin,index_pin):
    r=n.json_pinned(catalog,pin,32<<20);root=catalog.parent;n.private(root,True)
    n.need(r['schema']=='sml.native-candidate-catalog/v1' and r['native_index_sha256']==index_pin and all(r[k] is False for k in ('rights_verified','history_verified','admitted','training_started')),'prepared catalog scope')
    n.require_profile([(s['kind'],None,s['sha256']) for s in r['source_catalogs']],r['source_profile'])
    source_pins={s['kind']:n.pin(s['sha256']) for s in r['source_catalogs']}
    n.need(list(source_pins)==sorted(source_pins),'source catalog order')
    batches=r['batches'];n.need(0<len(batches)<=4096,'native index input segment cap')
    c=r['capacity'];n.need(all(c[k] is True for k in ('r1_current_segments_fit','r1_current_postings_fit','near_current_docs_fit','near_current_metadata_fits','global_document_identities_unique')),'current exact join capacity')
    cid=['candidate_root\tcandidate_sha256'];idx=['index_path\tindex_sha256\tpostings'];body_map={};args=[];docs=body=postings=meta_bytes=matched=0
    for i,e in enumerate(batches,1):
        name=f'batch-{i:05}';n.need(e['path']==name,'batch ordering')
        part=root/name;n.private(part,True)
        br=n.json_pinned(part/'receipt.json',e['receipt_sha256'])
        n.need(br['source'] in source_pins and br['source_catalog_sha256']==source_pins[br['source']] and type(br['source_documents']) is int and 0<br['source_documents']<=800 and docs+br['source_documents']<=1_000_000 and body+br['body_bytes']<=10*GIB and meta_bytes+br['candidate_metadata_bytes']<=512<<20,'global source linkage or envelope')
        n.need(br['schema']=='sml.native-candidate-batch/v1' and br['candidate_sha256']==e['candidate_sha256'] and br['index_sha256']==e['index_sha256'] and br['language_observations_sha256']==e['language_observations_sha256'] and br['index_binary_sha256']==index_pin and br['lid_binary_sha256']==r['native_language_sha256'] and all(br[k] is False for k in ('admitted','training_started','rights_verified','history_verified','technical_domain_verified')),'prepared batch scope')
        root0=part/'r0';cp,mb,bb,_,_=n.read_candidates(root0,br['source_documents'])
        n.need(cp==br['candidate_sha256'] and mb==br['candidate_metadata_bytes'] and bb==br['body_bytes'],'prepared body roster')
        native_idx=part/'index'/'index.bin';h,size=n.hash_regular(native_idx,16<<20)
        nr,receipt_pin=n.read_tsv(part/'index'/'receipt.tsv')
        count=br['source_documents']*6
        n.need(h==br['index_sha256'] and size==40+97*count and nr['segment_sha256']==h and nr['source_sha256']==cp and receipt_pin==br['index_receipt_sha256'] and nr['admitted']=='false' and int(nr['records'])==br['source_documents'] and int(nr['postings'])==count,'prepared segment binding')
        lang,lp=n.read_tsv(part/'lang'/'receipt.tsv')
        n.need(lp==br['language_receipt_sha256'] and lang['input_sha256']==cp and int(lang['documents'])==br['source_documents'] and int(lang['matched'])==br['matched'] and n.hash_regular(part/'lang'/'observations.tsv',16<<20)[0]==lang['observations_sha256']==br['language_observations_sha256'] and all(lang[k]=='false' for k in ('rights_admitted','domain_admitted','split_admitted','training_started')),'prepared language binding')
        for line in (root0/'candidates.tsv').read_text().splitlines()[1:]:
            f=line.split('\t');k=doc_key(f[0]);n.need(k not in body_map,'duplicate global identity')
            body_map[k]=(root0/f[1],int(f[2]),f[3])
        cid.append(f'{root0}\t{cp}');idx.append(f'{native_idx}\t{h}\t{count}')
        args.extend([str(root0),cp]);docs+=br['source_documents'];body+=bb;meta_bytes+=mb;postings+=count;matched+=br['matched']
    for name,rows,expected in [('candidate-roots.tsv',cid,r['candidate_roots_sha256']),('index-catalog.tsv',idx,r['index_catalog_sha256'])]:
        b=('\n'.join(rows)+'\n').encode()
        h,s=n.hash_regular(root/name,32<<20);n.need(h==n.H(b)==expected and s==len(b),'sealed roster binding')
    n.need(r['totals']=={'documents':docs,'body_bytes':body,'metadata_bytes':meta_bytes,'language_matched':matched,'postings':postings} and docs==len(body_map) and 0<docs<=1_000_000 and 0<postings<=6_000_000 and 0<body<=10*GIB,'global roster accounting')
    return r,body_map,args

def native_prefix(binary,flags,out,stats,args,spool,part,timeout):
    subprocess.run([str(binary),*flags,str(out),str(stats['body_bytes']),str(spool),str(part),*args],check=True,timeout=timeout)
    r,pin=n.read_tsv(out/'receipt.tsv')
    h=hashlib.sha256()
    for x in args[1::2]:h.update(x.encode())
    n.need(r['catalog_pin_sequence_sha256']==h.hexdigest() and int(r['documents'])==stats['documents'] and int(r['input_bytes'])==stats['body_bytes'] and r['rights_admitted']=='false' and r['training_started']=='false','prefix roster/scope')
    return r,pin

def enough_free(p,live,reserve):
    return shutil.disk_usage(p).free>=live+reserve

def verify_positives(index,merged,near,body_map,postings,stage,reserve,timeout):
    r,rpin=n.read_tsv(near/'receipt.tsv')
    n.need(r['schema']=='SML_CORPUS_EXTERNAL_PREFIX_V1' and r['complete_prefix_join']=='true' and r['prefix_storage']=='compact_ordinal_recomputed' and r['rights_admitted']=='false' and r['training_started']=='false','complete near receipt scope')
    pair_file=near/'exact.tsv';h,s=n.hash_regular(pair_file,128<<20);n.need(h==r['exact_sha256'],'near pair pin')
    raw=pair_file.read_bytes();n.need(n.H(raw)==h and raw.startswith(HEADER) and raw.endswith(b'\n'),'near framing')
    rows=raw[len(HEADER):].splitlines(keepends=True)
    n.need(len(rows)==int(r['exact_positive']) and all(a<b for a,b in zip(rows,rows[1:])),'near pair roster')
    needed=set();parsed=[]
    for row in rows:
        a,b=row.decode('ascii').rstrip('\n').split('\t')
        n.need(re.fullmatch(r'[0-9a-f]{64}',a) and re.fullmatch(r'[0-9a-f]{64}',b) and a<b and a in body_map and b in body_map,'near pair identity')
        needed.update((a,b));parsed.append((row,body_map[a][1]+body_map[b][1]))
    fs=os.statvfs(stage);block=max(fs.f_frsize,4096);copy_bytes=sum(((body_map[i][1]+block-1)//block)*block for i in needed)
    n.need(enough_free(stage,copy_bytes,reserve) and (not fs.f_files or fs.f_favail>=len(needed)+1024),'positive verification workspace')
    out=stage/'positive-recheck';out.mkdir(mode=0o700);bodies=out/'bodies';bodies.mkdir(mode=0o700)
    for k in sorted(needed):
        src,b,pin=body_map[k];raw=src.read_bytes();n.need(len(raw)==b and n.H(raw)==pin,'recheck body pin');dest=bodies/(k+'.txt')
        with dest.open('xb') as f:f.write(raw)
    m,mp=n.read_tsv(merged/'receipt.tsv');idx=merged/'index.bin';ip=m['segment_sha256']
    n.need(n.hash_regular(idx,6_000_000*97+40)[0]==ip and int(m['postings'])==postings,'merged index recheck')
    chunk=[];size=0;number=0;verified=hashlib.sha256(HEADER);checked=0;checks=[]
    def emit():
        nonlocal chunk,size,number,checked
        if not chunk:return
        blob=HEADER+b''.join(chunk);p=out/f'edges-{number:05}.tsv';p.write_bytes(blob);dest=out/f'check-{number:05}'
        subprocess.run([str(index),'filter-near-wide',str(idx),ip,str(p),n.H(blob),str(bodies),str(dest),str(postings),str(len(chunk)),str(size)],check=True,timeout=timeout)
        r,rp=n.read_tsv(dest/'receipt.tsv')
        n.need(r['schema']=='SML_CORPUS_NEAR_FILTER_R2' and int(r['examined'])==int(r['verified'])==len(chunk) and r['rejected']=='0' and r['index_sha256']==ip and r['proposals_sha256']==n.H(blob) and r['verified_sha256']==n.H(blob) and (dest/'verified.tsv').read_bytes()==blob and r['split_admitted']=='false' and r['training_started']=='false','independent positive recheck')
        checks.append({'path':dest.name,'receipt_sha256':rp,'verified':len(chunk)})
        for row in chunk:verified.update(row)
        checked+=len(chunk);number+=1;chunk=[];size=0
    for row,b in parsed:
        if chunk and (len(chunk)>=4096 or size+b>60<<20):emit()
        n.need(0<b<=60<<20,'pair read envelope');chunk.append(row);size+=b
    emit();n.need(checked==len(rows) and verified.hexdigest()==h,'complete positive recheck')
    shutil.rmtree(bodies) # only this private, reconstructible temporary copy
    result={'schema':'sml.native-global-positive-recheck/v1','near_receipt_sha256':rpin,'merged_receipt_sha256':mp,'verified_pairs':checked,'verified_sha256':h,'checks':checks,'all_positive_edges_reverified':True,'independent_completeness_claim':False,'admitted':False,'training_started':False}
    data=n.canon(result);(out/'receipt.json').write_bytes(data)
    return n.H(data)

def exact_pair_budget(visits,occ,window_profile):
    n.need(type(visits) is int and type(occ) is int and 0<=occ<=visits and type(window_profile) is bool,'pair budget shape')
    return occ<=MAX_VISITS and (window_profile or visits<=MAX_VISITS)

def check_window_receipt(receipt,visits,occ):
    n.need(receipt['pair_enumeration']=='length_window_exact'
           and int(receipt['enumerated_pair_visits'])==occ
           and int(receipt['length_rejected_pair_visits'])==visits-occ
           and receipt['legacy_theoretical_visit_cap_fits']==str(visits<=MAX_VISITS).lower(),'length-window exact work receipt')

def run(catalog,pin,index,index_pin,prefix,prefix_pin,out,spool,part,reserve,timeout,window_profile=False):
    os.umask(0o077);check_binary(index,index_pin);check_binary(prefix,prefix_pin)
    n.need(type(window_profile) is bool and 0<spool<=MAX_SPOOL and 40<=part<=MAX_PART and reserve>=512<<20 and 1<=timeout<=3600,'global resource envelope')
    n.need(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink() and not out.is_relative_to(catalog.parent) and not catalog.is_relative_to(out),'global output path')
    r,bodies,args=read_bound_catalog(catalog,pin,index_pin);stats=r['totals']
    n.need(enough_free(out.parent,8*(97*stats['postings']+40*4096)+stats['metadata_bytes'],reserve),'global index workspace')
    stage=Path(tempfile.mkdtemp(prefix='.native-global-join-',dir=out.parent));report={'schema':'sml.native-global-preparation/v1','prepared_catalog_sha256':pin,'index_binary_sha256':index_pin,'prefix_binary_sha256':prefix_pin,'source_profile':r['source_profile'],'documents':stats['documents'],'body_bytes':stats['body_bytes'],'postings':stats['postings'],'rights_admitted':False,'history_admitted':False,'split_admitted':False,'training_started':False,'complete_prefix_join':False}
    if window_profile:report['pair_enumeration_profile']='length_window_exact'
    def finish(status):
        check_binary(index,index_pin);check_binary(prefix,prefix_pin)
        report['status']=status
        data=n.canon(report)
        with (stage/'receipt.json').open('xb') as f:f.write(data);f.flush();os.fsync(f.fileno())
        n.need(not out.exists() and not out.is_symlink(),'global output appeared')
        os.rename(stage,out)
        fd=os.open(out.parent,os.O_DIRECTORY|os.O_RDONLY);os.fsync(fd);os.close(fd)
        return {'receipt_sha256':n.H(data),**report}
    try:
        # Exact identity/provenance join across the entire declared roster, no partition split.
        subprocess.run([sys.executable,str(Path(__file__).with_name('merge_index_catalog.py')),str(index),str(catalog.parent/'index-catalog.tsv'),r['index_catalog_sha256'],str(stage/'merged'),str(stats['postings'])],check=True,timeout=timeout)
        mr,mp=n.read_tsv(stage/'merged'/'receipt.tsv')
        n.need(int(mr['identity_count'])==stats['documents'] and int(mr['postings'])==stats['postings'] and mr['admitted']=='false','global merge accounting')
        report['merged_receipt_sha256']=mp
        cap,cp=native_prefix(prefix,['--capacity-only','--rare-first','--short-quarantine'],stage/'capacity',stats,args,spool,part,timeout)
        n.need(cap['schema']=='SML_CORPUS_EXTERNAL_PREFIX_CAPACITY_V1' and cap['complete_prefix_join']=='false','capacity scope')
        report['capacity_receipt_sha256']=cp
        e,p=int(cap['shingle_entries']),int(cap['prefix_entries']);short=int(cap['ordinary_prepair_spool_bytes'])-32*e-36*p
        n.need(short>=0 and 0<=p<=e and e>0,'prepair capacity shape')
        # Compact census no vector writes, rank and all postings overlap in phase 1.
        census_spool=52*e+36*p;census_peak=max(52*e,12*e+36*p)
        if census_spool>spool or (40*int(cap['rare_max_posting_partition_upper_bytes'])+35)//36>part or not enough_free(stage,census_peak,reserve):
            return finish('blocked_collision_census_budget')
        census,cs=native_prefix(prefix,['--collision-census','--rare-first','--short-quarantine'],stage/'collision-census',stats,args,spool,part,timeout)
        n.need(census['schema']=='SML_CORPUS_EXTERNAL_PREFIX_COLLISION_CENSUS_V1' and census['complete_prefix_join']=='false' and int(census['shingle_entries'])==e and int(census['prefix_entries'])==p and int(census['census_spool_written_bytes'])==census_spool,'collision census binding')
        report['collision_census_sha256']=cs
        visits,occ=int(census['prefix_visits']),int(census['pair_occurrences'])
        n.need(0<=occ<=visits and int(census['occurrence_spool_bytes'])==8*occ and census['visit_cap_fits']==str(visits<=MAX_VISITS).lower() and census['occurrence_cap_fits']==str(occ<=MAX_VISITS).lower(),'collision census accounting')
        if not exact_pair_budget(visits,occ,window_profile):return finish('blocked_exact_pair_budget')
        # Every candidate occurrence produces at most one exact output row.
        # The compact phases retire all/rank data before vectors/pairs, so
        # cumulative writes and maximum simultaneous logical bytes differ.
        pair_bytes=8*occ+130*occ+len(HEADER)
        cumulative=84*e+36*p+short+pair_bytes
        peak=max(52*e,12*e+36*p,32*e+36*p+short+pair_bytes)
        report.update({'compact_cumulative_upper_bytes':cumulative,'compact_live_upper_bytes':peak,'prefix_visits':visits,'pair_occurrences':occ})
        if cumulative>spool or pair_bytes>MAX_SPOOL or not enough_free(stage,peak,reserve):return finish('blocked_compact_join_budget')
        nr,np=native_prefix(prefix,['--compact-window-rare-first' if window_profile else '--compact-rare-first','--short-quarantine'],stage/'near',stats,args,spool,part,timeout)
        n.need(nr['complete_prefix_join']=='true' and nr['prefix_storage']=='compact_ordinal_recomputed' and int(nr['prefix_visits'])==visits and int(nr['pair_occurrences'])==occ and 0<=int(nr['exact_positive'])<=int(nr['unique_candidates'])<=occ and 0<=int(nr['comparison_work'])<=1_000_000_000 and int(nr['spool_written_bytes'])<=cumulative,'complete compact receipt')
        if window_profile:
            check_window_receipt(nr,visits,occ)
            report.update({'enumerated_pair_visits':occ,'length_rejected_pair_visits':visits-occ})
        report['near_receipt_sha256']=np
        if (stage/'near'/'exact.tsv').stat().st_size>128<<20:return finish('blocked_positive_recheck_capacity')
        report['positive_recheck_sha256']=verify_positives(index,stage/'merged',stage/'near',bodies,stats['postings'],stage,reserve,timeout)
        report['complete_prefix_join']=True
        check_binary(index,index_pin);check_binary(prefix,prefix_pin)
        return finish('exact_global_preparation_complete')
    except BaseException:shutil.rmtree(stage,ignore_errors=True);raise

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--catalog',nargs=2,required=True);p.add_argument('--index',nargs=2,required=True);p.add_argument('--prefix',nargs=2,required=True);p.add_argument('--out',type=Path,required=True);p.add_argument('--spool-bytes',type=int,required=True);p.add_argument('--partition-bytes',type=int,required=True);p.add_argument('--reserve-bytes',type=int,required=True);p.add_argument('--step-timeout',type=int,default=600);p.add_argument('--length-window-profile',action='store_true');a=p.parse_args()
    try:print(json.dumps(run(Path(a.catalog[0]),a.catalog[1],Path(a.index[0]),a.index[1],Path(a.prefix[0]),a.prefix[1],a.out,a.spool_bytes,a.partition_bytes,a.reserve_bytes,a.step_timeout,a.length_window_profile),sort_keys=True))
    except (ValueError,OSError,KeyError,TypeError,subprocess.SubprocessError) as e:p.exit(2,f'NATIVE_GLOBAL_PREPARATION_REFUSED: {e}\n')
