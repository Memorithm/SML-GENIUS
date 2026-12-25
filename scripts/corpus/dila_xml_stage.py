#!/usr/bin/env python3
"""Bounded pinned DILA ZIP/XML adapter to unreviewed Corpus Factory JSONL.
Retain provenance, exclude linked/reference metadata, never mint rights or TEST.
"""
import argparse,collections,hashlib,json,os,pathlib,re,stat,tempfile,xml.etree.ElementTree as ET,zipfile
MAX_ARCHIVE=64*1024*1024
MAX_EXPANDED=128*1024*1024
MAX_MEMBERS=10000
MAX_DOCS=4096
MAX_XML=512*1024
MAX_BODY=256*1024
MAX_SHARD=4*1024*1024
MAX_OUTPUT=32*1024*1024
ID=re.compile(r'F\d+\Z')
PIN=re.compile(r'[0-9a-f]{64}\Z')
NS='{http://purl.org/dc/elements/1.1/}'
EXCLUDED={'QuiPeutMAider','Reference','VoirAussi','ServiceEnLigne','PourEnSavoirPlus','Definition','Abreviation','LienExterne','OuSAdresser','Contact','RessourceWeb'}
CONTENT={'Introduction','Texte','ListeSituations','Chapitre','SousChapitre'}
def h(data):return hashlib.sha256(data).hexdigest()
def canon(x):return json.dumps(x,ensure_ascii=False,separators=(',',':'),sort_keys=True,allow_nan=False).encode('utf-8')
def require(ok,s):
 if not ok:raise ValueError(s)
def pinned(path,pin,maximum):
 p=pathlib.Path(path);require(p.is_absolute() and p.resolve(strict=True)==p and p.is_file(),'input alias or missing');require(type(pin) is str and PIN.fullmatch(pin) and pin!='0'*64,'pin')
 with p.open('rb') as f:data=f.read(maximum+1)
 require(0<len(data)<=maximum and h(data)==pin,'pinned input size or digest');return data
class NoDtdTreeBuilder(ET.TreeBuilder):
 def doctype(self,name,pubid,system):
  raise ValueError('xml shape or doctype')
def parse_xml(raw):
 # Refuse at the parser boundary, including UTF-16 (byte scans alone miss it).
 if not 0<len(raw)<=MAX_XML or b'<!DOCTYPE' in raw.upper() or b'<!ENTITY' in raw.upper():raise ValueError('xml shape or doctype')
 return ET.fromstring(raw,parser=ET.XMLParser(target=NoDtdTreeBuilder()))
def read_xml(raw,content=CONTENT):
 doc=parse_xml(raw);parts=[]
 def walk(node):
  tag=node.tag.rsplit('}',1)[-1]
  if tag in EXCLUDED:return
  if tag=='Paragraphe':
   p=' '.join(''.join(node.itertext()).split())
   if len(p)>=32:parts.append(p)
   return
  for child in node:walk(child)
 for node in doc:
  if node.tag in content:walk(node)
 data='\n\n'.join(parts).encode('utf-8');require(128<=len(data)<=MAX_BODY,'clean prose bound');return doc,data.decode('utf-8')
def stage(archive,archive_pin,index,index_pin,evidence,evidence_pin,out):
 out=pathlib.Path(out);require(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),'output alias or exists')
 for p in (archive,index,evidence):require(not out.is_relative_to(pathlib.Path(p)),'output overlap')
 e=json.loads(pinned(evidence,evidence_pin,128*1024));require(e['archive_sha256']==archive_pin and e['index_sha256']==index_pin and e['publisher']=='DILA' and e['license'].startswith('Licence Ouverte 2.0') and e['status'].startswith('candidate-not-admitted'),'source evidence mismatch')
 require(e['download'].startswith('https://lecomarquage.service-public.gouv.fr/') and e['source'].startswith('https://www.data.gouv.fr/datasets/') and type(e.get('archive_last_modified')) is str and re.fullmatch(r'\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z',e['archive_last_modified']) and PIN.fullmatch(e.get('response_headers_sha256','')),'source locator/date evidence')
 profile='particular' if e['download']=='https://lecomarquage.service-public.gouv.fr/vdd/3.5/part/zip/vosdroits-latest.zip' else 'pro'
 if profile=='particular':require(e['source']=='https://www.data.gouv.fr/datasets/fiches-pratiques-et-ressources-de-service-public-gouv-fr-particuliers','source profile mismatch')
 source_key='dila-part' if profile=='particular' else 'dila-pro'
 publisher_name='Service-Public.gouv.fr / DILA' if profile=='particular' else 'Entreprendre.Service-Public.gouv.fr / DILA'
 max_expanded=192*1024*1024 if profile=='particular' else MAX_EXPANDED
 max_output=96*1024*1024 if profile=='particular' else MAX_OUTPUT
 index_bytes=pinned(index,index_pin,16*1024*1024);require(index_bytes.endswith(b'\n'),'index framing');rows=[json.loads(line) for line in index_bytes.splitlines()];require(0<len(rows)<=MAX_DOCS and len(rows)==e['document_count'],'index size')
 ids=set()
 for r in rows:
  require(type(r) is dict and type(r.get('id')) is str and ID.fullmatch(r['id']) and r['id'] not in ids and type(r.get('sha256')) is str and PIN.fullmatch(r['sha256']) and (profile=='particular' or (r.get('language')=='Fr' and r.get('publisher')=="Direction de l'information légale et administrative")),'index identity');ids.add(r['id'])
 archive_bytes=pinned(archive,archive_pin,MAX_ARCHIVE);require(len(archive_bytes)==e['archive_bytes'],'archive byte count')
 import io
 stage=pathlib.Path(tempfile.mkdtemp(prefix='.dila-corpus-stage-',dir=out.parent));os.chmod(stage,0o700)
 totals=collections.Counter();shards=[];current=[];current_bytes=0;ledger=[]
 def flush():
  nonlocal current,current_bytes
  if not current:return
  data=b''.join(current);name=f'dila-{len(shards):04}.jsonl';path=stage/name
  with path.open('xb') as f:f.write(data);f.flush();os.fsync(f.fileno())
  shards.append({'name':name,'sha256':h(data),'bytes':len(data),'documents':len(current)});current=[];current_bytes=0
 with zipfile.ZipFile(io.BytesIO(archive_bytes)) as z:
  members=z.infolist();names=[x.filename for x in members];require(len(names)==len(set(names))==e['members'] and len(names)<=MAX_MEMBERS and sum(x.file_size for x in members)==e['expanded_bytes'] and sum(x.file_size for x in members)<=max_expanded,'archive roster/expanded bounds')
  require(all(not x.flag_bits&1 and not x.is_dir() and '/' not in x.filename and '\\' not in x.filename and not stat.S_ISLNK(x.external_attr>>16) for x in members),'unsafe archive member')
  if profile=='particular':
   require({x.filename for x in members if re.fullmatch(r'F\d+\.xml',x.filename)}=={r['id']+'.xml' for r in rows},'incomplete particular source roster')
  for r in sorted(rows,key=lambda x:x['id']):
   id=r['id'];member=z.getinfo(id+'.xml')
   if profile=='particular' and member.file_size>MAX_XML:
    require(member.file_size<=32*1024*1024,'oversized source hash cap')
    hh=hashlib.sha256();n=0
    with z.open(member) as f:
     while True:
      b=f.read(65536)
      if not b:break
      n+=len(b);require(n<=member.file_size,'oversized source length drift');hh.update(b)
    require(n==member.file_size and hh.hexdigest()==r['sha256'],'oversized source pin mismatch')
    totals['source_bytes']+=n;totals['source_documents']+=1;totals['refused']+=1
    ledger.append({'id':id,'source_sha256':r['sha256'],'source_url':r['source_url'],'archive_sha256':archive_pin,'source_date':r['source_date'],'rights_status':'PENDING_INDEPENDENT_REVIEW','status':'REFUSED','reason':'xml cap before parse'})
    continue
   require(member.file_size<=MAX_XML,'xml cap before decompression');raw=z.read(member);require(len(raw)==member.file_size and h(raw)==r['sha256'],'source document pin mismatch');totals['source_bytes']+=len(raw);totals['source_documents']+=1
   base={'id':id,'source_sha256':r['sha256'],'source_url':r['source_url'],'archive_sha256':archive_pin,'source_date':r['source_date'],'rights_status':'PENDING_INDEPENDENT_REVIEW'}
   try:
    doc,text=read_xml(raw,CONTENT|{'QuestionReponse','CommentFaireSi'} if profile=='particular' else CONTENT);require(doc.findtext(NS+'language')=='Fr' and doc.findtext(NS+'publisher')==r['publisher']=="Direction de l'information légale et administrative" and doc.findtext(NS+'identifier')==id,'document metadata mismatch');rights=doc.findtext(NS+'rights');require(rights and rights.startswith('https://www.service-public.gouv.fr/'),'missing document rights URL')
    body=text.encode('utf-8');candidate={'id':source_key+'-'+id,'text':text,'media':[],'metadata':{'source':source_key,'revision':archive_pin,'url':r['source_url'],'title':r['title'],'creator':publisher_name,'author_group':'dila','source_family':source_key,'translation_group':source_key+'-'+id,'language':'fr','domain':'administrative','license':'LO-2.0'}};line=canon(candidate)+b'\n';require(len(line)<=MAX_SHARD,'single shard record cap');require(totals['jsonl_bytes']+len(line)<=max_output,'aggregate output cap')
   except (ValueError,ET.ParseError) as exc:
    reason=str(exc)
    if reason in ('aggregate output cap','single shard record cap'):raise
    totals['refused']+=1;ledger.append(dict(base,status='REFUSED',reason=reason));continue
   if current_bytes+len(line)>MAX_SHARD:flush()
   current.append(line);current_bytes+=len(line);totals['accepted_unreviewed']+=1;totals['clean_body_bytes']+=len(body);totals['jsonl_bytes']+=len(line);ledger.append(dict(base,status='STAGED_UNREVIEWED',document_rights_url=rights,body_sha256=h(body),body_bytes=len(body)))
  flush()
 require(totals['source_documents']==len(rows)==totals['accepted_unreviewed']+totals['refused'] and bool(shards),'incomplete source disposition')
 ledger_data=b''.join(canon(x)+b'\n' for x in ledger)
 with (stage/'source-ledger.jsonl').open('xb') as f:f.write(ledger_data);f.flush();os.fsync(f.fileno())
 result={'schema':'SML_DILA_CORPUS_STAGE_R3','source_evidence_sha256':evidence_pin,'archive_sha256':archive_pin,'index_sha256':index_pin,'ledger_sha256':h(ledger_data),'attribution':{'publisher':publisher_name,'download_url':e['download'],'archive_name':pathlib.Path(archive).name,'retrieved':e['retrieved'],'archive_last_modified':e['archive_last_modified'],'response_headers_sha256':e['response_headers_sha256']},'counts':dict(totals),'shards':shards,'rights_review_minted':False,'admitted':False,'training_started':False}
 with (stage/'receipt.json').open('xb') as f:f.write(canon(result)+b'\n');f.flush();os.fsync(f.fileno())
 fd=os.open(stage,os.O_DIRECTORY);os.fsync(fd);os.close(fd);require(not out.exists() and not out.is_symlink(),'output appeared');os.rename(stage,out);fd=os.open(out.parent,os.O_DIRECTORY);os.fsync(fd);os.close(fd);return result
if __name__=='__main__':
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('archive');p.add_argument('archive_pin');p.add_argument('index');p.add_argument('index_pin');p.add_argument('evidence');p.add_argument('evidence_pin');p.add_argument('out');a=p.parse_args();os.umask(0o077)
 try:r=stage(a.archive,a.archive_pin,a.index,a.index_pin,a.evidence,a.evidence_pin,a.out)
 except (ValueError,OSError,KeyError,zipfile.BadZipFile) as exc:p.exit(2,f'DILA_STAGE_REFUSED: {exc}\n')
 print(json.dumps(r['counts'],sort_keys=True));print('DILA_STAGE_UNREVIEWED_ONLY',len(r['shards']))
