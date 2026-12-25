#!/usr/bin/env python3
"""Read-only pinned inventory of the official DILA Particuliers archive.

Hashes every F document; oversized XML is hashed in chunks but never parsed.
No legal decision, no admission, no external access.
"""
import argparse, datetime, email.utils, hashlib, json, os, pathlib, re, stat, xml.etree.ElementTree as ET, zipfile

from dila_xml_stage import parse_xml

NS='{http://purl.org/dc/elements/1.1/}'
MAX_ARCHIVE=32*1024*1024
MAX_EXPANDED=192*1024*1024
MAX_MEMBER=32*1024*1024
MAX_XML=512*1024
URL="https://lecomarquage.service-public.gouv.fr/vdd/3.5/part/zip/vosdroits-latest.zip"
SOURCE="https://www.data.gouv.fr/datasets/fiches-pratiques-et-ressources-de-service-public-gouv-fr-particuliers"
def digest(b):return hashlib.sha256(b).hexdigest()
def require(ok,msg):
    if not ok:raise ValueError(msg)
def run(archive,pin,headers,headers_pin,out):
    for p in (archive,headers):
        require(p.is_absolute() and p.resolve(strict=True)==p and p.is_file(),"input alias")
    require(0<archive.stat().st_size<=MAX_ARCHIVE and 0<headers.stat().st_size<=65536,"file cap")
    raw=archive.read_bytes();hdr=headers.read_bytes();require(digest(raw)==pin and digest(hdr)==headers_pin,"input pin mismatch")
    dates=[l.split(b':',1)[1].strip().decode('ascii') for l in hdr.splitlines() if l.lower().startswith(b'last-modified:')]
    require(len(dates)==1,"date header")
    date=email.utils.parsedate_to_datetime(dates[0]).astimezone(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    require(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),"output alias")
    import io
    records=[]
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        members=z.infolist();names=[m.filename for m in members];expanded=sum(m.file_size for m in members)
        require(len(names)==len(set(names))<=10000 and expanded<=MAX_EXPANDED,"archive roster or expansion")
        require(all(not m.flag_bits&1 and not m.is_dir() and "/" not in m.filename and "\\" not in m.filename and not stat.S_ISLNK(m.external_attr>>16) for m in members),"unsafe member")
        for m in sorted(members,key=lambda p:p.filename):
            if not re.fullmatch(r'F\d+\.xml',m.filename):continue
            require(0<m.file_size<=MAX_MEMBER,"member cap");id=m.filename[:-4];sha=hashlib.sha256();n=0;buf=bytearray()
            with z.open(m) as f:
                while True:
                    b=f.read(65536)
                    if not b:break
                    n+=len(b);require(n<=m.file_size,"member length drift");sha.update(b)
                    if m.file_size<=MAX_XML:buf.extend(b)
            require(n==m.file_size,"member truncation")
            row={'id':id,'sha256':sha.hexdigest(),'source_url':'https://www.service-public.gouv.fr/particuliers/vosdroits/'+id,'source_date':date,'title':id,'language':None,'publisher':None,'bytes':n,'metadata_observed':False}
            if n<=MAX_XML:
                try:
                    d=parse_xml(buf)
                    row.update(title=d.findtext(NS+'title') or id,language=d.findtext(NS+'language'),publisher=d.findtext(NS+'publisher'),source_date=d.findtext(NS+'date') or date,metadata_observed=True)
                except (ET.ParseError,ValueError):pass
            records.append(row)
        require(0<len(records)<=4096,"document roster cap")
    index=b''.join(json.dumps(r,ensure_ascii=False,sort_keys=True,separators=(',',':')).encode()+b'\n' for r in records)
    evidence={'archive_bytes':len(raw),'archive_last_modified':date,'archive_sha256':pin,'index_sha256':digest(index),'document_count':len(records),'members':len(names),'expanded_bytes':expanded,'publisher':'DILA','license':'Licence Ouverte 2.0 (dataset declaration; record rights review pending)','download':URL,'source':SOURCE,'retrieved':datetime.datetime.now(datetime.timezone.utc).date().isoformat(),'response_headers_sha256':headers_pin,'status':'candidate-not-admitted; exposure not verified; no training or TEST'}
    import tempfile,shutil
    stage=pathlib.Path(tempfile.mkdtemp(prefix='.dila-part-roster-',dir=out.parent));os.chmod(stage,0o700)
    try:
        for name,data in [('source-index.jsonl',index),('source-evidence.json',json.dumps(evidence,sort_keys=True).encode()+b'\n')]:
            with (stage/name).open('xb') as f:f.write(data);f.flush();os.fsync(f.fileno())
        require(not out.exists() and not out.is_symlink(),"output appeared")
        os.rename(stage,out)
    except Exception:
        shutil.rmtree(stage,ignore_errors=True);raise
    print(json.dumps({'documents':len(records),'record_bytes':sum(r['bytes'] for r in records),'metadata_observed':sum(r['metadata_observed'] for r in records),'oversized':sum(r['bytes']>MAX_XML for r in records),'index_sha256':digest(index),'admitted':False},sort_keys=True))
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('archive',type=pathlib.Path);p.add_argument('archive_pin');p.add_argument('headers',type=pathlib.Path);p.add_argument('headers_pin');p.add_argument('out',type=pathlib.Path);a=p.parse_args()
    try:run(a.archive,a.archive_pin,a.headers,a.headers_pin,a.out)
    except (ValueError,OSError,zipfile.BadZipFile) as e:p.exit(2,f'DILA_ROSTER_REFUSED: {e}\n')
