#!/usr/bin/env python3
"""Hierarchical merge of a sealed R1 metadata index catalog; bounded, no corpus admission."""
import argparse,hashlib,json,os,pathlib,re,shutil,subprocess,tempfile
HEADER="index_path\tindex_sha256\tpostings"
MAX_INPUTS=4096
MAX_POSTINGS=6_000_000
FAN_IN=32
RECORD_BYTES=97
HEADER_BYTES=40
def H(b):return hashlib.sha256(b).hexdigest()
def fail_if(ok,msg):
    if not ok:raise ValueError(msg)
def file_sha(p):
    h=hashlib.sha256()
    with p.open('rb') as f:
        for b in iter(lambda:f.read(1024*1024),b''):h.update(b)
    return h.hexdigest()
def check(p,pin,n):
    fail_if(p.is_absolute() and p.resolve(strict=True)==p and p.is_file(),'noncanonical input')
    fail_if(0<n<=MAX_POSTINGS and p.stat().st_size==HEADER_BYTES+RECORD_BYTES*n and re.fullmatch(r'[0-9a-f]{64}',pin) and pin!='0'*64,'segment shape')
    fail_if(file_sha(p)==pin,'segment pin mismatch')
def merge(native,catalog,pin,out,cap,lease_fd=None):
    if lease_fd is not None:
        # Only the durable orchestrator supplies the inherited stage lock.
        # Check the canonical stage lock identity before passing it on.
        import stat
        lock=out.parent/'lock';held=os.fstat(lease_fd);entry=lock.lstat()
        fail_if(lease_fd>2 and stat.S_ISREG(held.st_mode) and not lock.is_symlink() and (held.st_dev,held.st_ino)==(entry.st_dev,entry.st_ino) and held.st_uid==os.getuid() and held.st_mode&0o077==0,'lease descriptor identity')
    lease_fds=() if lease_fd is None else (lease_fd,)
    fail_if(native.is_absolute() and native.resolve(strict=True)==native and native.is_file(),'native binary path')
    fail_if(catalog.is_absolute() and catalog.resolve(strict=True)==catalog and catalog.is_file(),'catalog path')
    fail_if(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),'output alias')
    fail_if(0<cap<=MAX_POSTINGS and catalog.stat().st_size<=8*1024*1024,'envelope')
    raw=catalog.read_bytes();fail_if(H(raw)==pin and raw.endswith(b'\n') and b'\r' not in raw,'catalog pin or framing')
    lines=raw.decode().splitlines();fail_if(lines[0]==HEADER and 0<len(lines)-1<=MAX_INPUTS,'catalog shape')
    entries=[];paths=set();total=0
    for line in lines[1:]:
        fields=line.split('\t');fail_if(len(fields)==3,'catalog row')
        p=pathlib.Path(fields[0]);n=int(fields[2]);check(p,fields[1],n)
        fail_if(p not in paths and not p.is_relative_to(out),'duplicate path or output overlap');paths.add(p);total+=n
        fail_if(total<=cap,'catalog total posting cap')
        entries.append((p,fields[1],n))
    entries.sort(key=lambda e:(e[1],str(e[0])))
    stage=pathlib.Path(tempfile.mkdtemp(prefix='.wide-index-catalog-',dir=out.parent));os.chmod(stage,0o700)
    levels=[];current=entries
    try:
        level=0
        while len(current)>FAN_IN:
            nxt=[]
            for j in range(0,len(current),FAN_IN):
                group=current[j:j+FAN_IN];result=stage/f'level-{level:03}-{j//FAN_IN:04}'
                nxt.append(one(native,group,result,cap,lease_fds))
            levels.append({'level':level,'input_segments':len(current),'output_segments':len(nxt)})
            current=nxt;level+=1
        final=stage/'final';entry=one(native,current,final,cap,lease_fds)
        receipt={'schema':'SML_CORPUS_INDEX_HIERARCHICAL_V1','catalog_sha256':pin,'original_segments':len(entries),'original_postings':total,'levels':levels,'index_sha256':entry[1],'merged_postings':entry[2],'edges_sha256':file_sha(final/'edges.bin'),'split_admitted':False,'training_started':False}
        with (final/'catalog-receipt.json').open('x') as f:json.dump(receipt,f,sort_keys=True);f.write('\n');f.flush();os.fsync(f.fileno())
        fail_if(not out.exists() and not out.is_symlink(),'output appeared');os.rename(final,out);shutil.rmtree(stage)
        print(json.dumps(receipt,sort_keys=True))
    except Exception:shutil.rmtree(stage,ignore_errors=True);raise
def one(native,group,out,cap,lease_fds=()):
    args=[str(native),'merge-wide',str(out),str(min(cap,sum(e[2] for e in group)))]
    for p,pin,n in group:args.extend([str(p),pin])
    subprocess.run(args,check=True,pass_fds=lease_fds)
    r=dict(l.split('\t') for l in (out/'receipt.tsv').read_text().splitlines())
    fail_if(r['admitted']=='false' and int(r['postings'])<=sum(e[2] for e in group),'native merge receipt')
    p=out/'index.bin';check(p,r['segment_sha256'],int(r['postings']))
    return p,r['segment_sha256'],int(r['postings'])
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('native',type=pathlib.Path);p.add_argument('catalog',type=pathlib.Path);p.add_argument('sha');p.add_argument('out',type=pathlib.Path);p.add_argument('cap',type=int);p.add_argument('--lease-fd',type=int);a=p.parse_args()
    try:merge(a.native,a.catalog,a.sha,a.out,a.cap,a.lease_fd)
    except (ValueError,OSError,subprocess.CalledProcessError) as e:p.exit(2,f'INDEX_CATALOG_REFUSED: {e}\n')
