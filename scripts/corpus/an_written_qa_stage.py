#!/usr/bin/env python3
"""Stage historical official paired questions and replies; no truth/rights/PII or TRAIN admission."""
import argparse,collections,datetime,hashlib,html.parser,json,os,re,shutil,stat,tempfile,zipfile
from pathlib import Path
SOURCES={
15:('https://data.assemblee-nationale.fr/static/openData/repository/15/questions/questions_ecrites/Questions_ecrites_XV.json.zip','https://data.assemblee-nationale.fr/archives-anterieures/archives-15e/questions-ecrites','2022-06-21',110030949,'fd1c7027fb32c917d9be62b85f574b8e','0f51e65614cb3bfd87796546bac1cc12f4e98f228e6a8c522e1149dca66935bc',45665,274654080),
16:('https://data.assemblee-nationale.fr/static/openData/repository/16/questions/questions_ecrites/Questions_ecrites.json.zip','https://data.assemblee-nationale.fr/archives-16e/questions/questions-ecrites','2024-06-28',46599706,'0cbeecec01c74f9318385c809a4d1573','735e87226124fcb1bdcf38a034eaacffd32e241501979d9cbbab52d63ed692f5',18710,123604213)}
LICENSE='https://data.assemblee-nationale.fr/licence-ouverte-open-licence'
MAX_MEMBER=256<<10;MAX_BODY=48<<10;MAX_SHARD=4<<20;MAX_ROWS=800
CONTACT=re.compile(r'(?i)\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b|\bhttps?://\S+|(?<!\d)(?:\+33\s*|0)[1-9](?:[ .-]?\d{2}){4}(?!\d)')
H=lambda b:hashlib.sha256(b).hexdigest()
def enc(v):return json.dumps(v,ensure_ascii=False,sort_keys=True,separators=(',',':'),allow_nan=False).encode()+b'\n'
def need(ok,msg):
    if not ok:raise ValueError(msg)
def pairs(values):
    out={}
    for k,v in values:
        need(k not in out,'duplicate JSON field')
        out[k]=v
    return out
class Withhold(ValueError):pass
def require(ok,code):
    if not ok:raise Withhold(code)
class Prose(html.parser.HTMLParser):
    def __init__(self):super().__init__(convert_charrefs=True);self.stack=[];self.words=[]
    def handle_starttag(self,t,a):
        require(t in ('br','em') and not a,'markup_or_table')
        if t=='br':self.words.append(' ')
        else:self.stack.append(t)
    def handle_startendtag(self,t,a):
        require(t=='br' and not a,'markup_or_table');self.words.append(' ')
    def handle_endtag(self,t):
        require(t=='em' and self.stack and self.stack[-1]==t,'markup_or_table');self.stack.pop()
    def handle_data(self,d):
        require('<' not in d and '>' not in d and '\x00' not in d,'markup_or_table');self.words.append(d)
    def handle_comment(self,d):raise Withhold('markup_or_table')
    def handle_decl(self,d):raise Withhold('markup_or_table')
    def handle_pi(self,d):raise Withhold('markup_or_table')
    def unknown_decl(self,d):raise Withhold('markup_or_table')
def plain(v):
    require(type(v) is str and 0<len(v.encode())<=MAX_MEMBER,'text_shape')
    p=Prose();p.feed(v);p.close();require(not p.stack,'markup_or_table')
    t=' '.join(''.join(p.words).split())
    require(len(t.encode())>=128,'short_text')
    require(not CONTACT.search(t),'contact_pattern')
    return t
def payload(q,side,edition):
    outer=q.get('textesQuestion' if side=='question' else 'textesReponse')
    if side=='answer' and outer is None:raise Withhold('no_answer')
    name='texteQuestion' if side=='question' else 'texteReponse'
    require(isinstance(outer,dict) and set(outer)=={name},'text_shape')
    data=outer[name]
    if isinstance(data,list):raise Withhold('multiple_versions')
    require(isinstance(data,dict) and set(data)=={'infoJO','texte'},'text_shape')
    m=data['infoJO'];require(isinstance(m,dict) and m.get('typeJO')=='JO_QUESTION','date_shape')
    date=m.get('dateJO');require(isinstance(date,str),'date_shape')
    fmt='%d/%m/%Y' if edition==15 else '%Y-%m-%d'
    try:
        dt=datetime.datetime.strptime(date,fmt).date()
    except ValueError:raise Withhold('date_shape')
    require(dt.strftime(fmt)==date and dt.isoformat()<=SOURCES[edition][2],'date_shape')
    return dt.isoformat(),plain(data['texte'])
def record(raw,uid,edition):
    q=json.loads(raw,object_pairs_hook=pairs)
    need(isinstance(q,dict) and set(q)=={'question'},'root shape')
    q=q['question'];need(q.get('uid')==uid and q.get('type')=='QE' and q.get('identifiant',{}).get('legislature')==str(edition),'question identity')
    qdate,question=payload(q,'question',edition)
    adate,answer=payload(q,'answer',edition)
    require(qdate<=adate,'answer_before_question')
    text=f'Question publiée le {qdate} :\n{question}\n\nRéponse gouvernementale publiée le {adate} :\n{answer}'
    require(len(text.encode())<=MAX_BODY,'body_budget')
    source=SOURCES[edition];pid=H(question.encode()+b'\0'+answer.encode())
    doc={'id':f'an-qe-{uid}','text':text,'media':[],'metadata':{'source':f'assemblee-nationale-questions-{edition}','revision':source[5],'url':source[0],'title':f'Question écrite {uid} ({qdate})','creator':'Assemblée nationale','author_group':'assemblee-nationale','source_family':'assemblee-nationale-questions','translation_group':f'an-qe-{uid}','language':'fr','domain':'historical-government-qa-candidate','license':'Etalab-Open-License','source_last_update':source[2],'source_catalog_url':source[1],'license_url':LICENSE,'question_date':qdate,'answer_date':adate,'historical_reply_not_truth_verified':True}}
    return doc,pid,len(question.encode())+len(answer.encode())
def hashfile(f):
    f.seek(0);h=hashlib.sha256();m=hashlib.md5(usedforsecurity=False)
    for b in iter(lambda:f.read(1<<20),b''):h.update(b);m.update(b)
    f.seek(0);return h.hexdigest(),m.hexdigest()
def stage(archives,out):
    os.umask(0o077);need(set(archives)=={15,16},'exact archive roster')
    need(out.is_absolute() and out.parent.resolve(strict=True)==out.parent and not out.exists() and not out.is_symlink(),'output path')
    tmp=Path(tempfile.mkdtemp(prefix='.an-qa-stage-',dir=out.parent));rows=[];row_bytes=0;shards=[];counts=collections.Counter();by_edition={};seen=set();pairs_seen={};doc_ids=set()
    def emit():
        nonlocal rows,row_bytes
        if not rows:return
        b=b''.join(rows);need(len(b)==row_bytes and len(b)<=MAX_SHARD,'shard budget')
        name=f'candidate-{len(shards):05}.jsonl'
        with (tmp/name).open('xb') as f:f.write(b);f.flush();os.fsync(f.fileno())
        shards.append({'name':name,'sha256':H(b),'bytes':len(b),'documents':len(rows)});rows=[];row_bytes=0
    try:
        with (tmp/'ledger.jsonl').open('xb') as ledger:
            for edition,archive in sorted(archives.items()):
                source=SOURCES[edition];s=archive.lstat();need(archive.is_absolute() and archive.resolve(strict=True)==archive and stat.S_ISREG(s.st_mode) and s.st_uid==os.getuid() and s.st_nlink==1 and s.st_mode&0o077==0 and s.st_size==source[3],'archive path/size')
                local=collections.Counter()
                with archive.open('rb') as f:
                    start=os.fstat(f.fileno());need((start.st_dev,start.st_ino,start.st_size,start.st_mtime_ns)==(s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns),'archive drift')
                    need(hashfile(f)==(source[5],source[4]),'archive digest')
                    with zipfile.ZipFile(f) as z:
                        entries=sorted(z.infolist(),key=lambda x:x.filename)
                        need(len(entries)==source[6] and sum(x.file_size for x in entries)==source[7],'member roster')
                        for info in entries:
                            match=re.fullmatch(fr'json/(QANR5L{edition}QE[0-9]+)\.json',info.filename)
                            need(match and not info.is_dir() and not info.flag_bits&1 and 0<info.file_size<=MAX_MEMBER and (info.external_attr>>16&0o170000) in (0,0o100000),'member contract')
                            uid=match[1];need(uid not in seen,'duplicate member');seen.add(uid)
                        for info in entries:
                            uid=Path(info.filename).stem
                            with z.open(info) as inp:raw=inp.read(MAX_MEMBER+1)
                            need(len(raw)==info.file_size,'member size')
                            local['source_records']+=1
                            entry={'uid':uid,'edition':edition,'source_member_sha256':H(raw)}
                            try:
                                doc,pid,body=record(raw,uid,edition)
                                entry['pair_sha256']=pid
                                if pid in pairs_seen:
                                    entry.update({'status':'duplicate_pair','first_candidate_id':pairs_seen[pid]});local['duplicate_pair']+=1
                                else:
                                    pairs_seen[pid]=doc['id'];doc_ids.add(doc['id']);b=enc(doc)
                                    if len(rows)>=MAX_ROWS or row_bytes+len(b)>MAX_SHARD:emit()
                                    need(len(b)<=MAX_SHARD,'row bound')
                                    rows.append(b);row_bytes+=len(b);n=len(doc['text'].encode());local.update({'candidate':1,'candidate_body_bytes':n,'normalized_source_text_bytes':body});entry.update({'status':'candidate','candidate_id':doc['id'],'candidate_body_sha256':H(doc['text'].encode()),'bytes':n})
                            except Withhold as e:
                                code=str(e);need(code in ('no_answer','multiple_versions','text_shape','date_shape','markup_or_table','short_text','contact_pattern','answer_before_question','body_budget'),'withhold category')
                                entry['status']=code;local[code]+=1
                            ledger.write(enc(entry))
                    need(hashfile(f)==(source[5],source[4]),'archive drift after read')
                need(local['source_records']==source[6] and local['source_records']==sum(v for k,v in local.items() if k not in ('source_records','candidate_body_bytes','normalized_source_text_bytes')),'census')
                counts.update(local);by_edition[str(edition)]=dict(local)
            emit();ledger.flush();os.fsync(ledger.fileno())
        with (tmp/'ledger.jsonl').open('rb') as f:lp=hashlib.file_digest(f,'sha256').hexdigest()
        # Verify all existing actual R0-shaped rows against exact ledger.
        roster={}
        with (tmp/'ledger.jsonl').open('rb') as f:
            seen_again=set();reasons=collections.Counter()
            for l in f:
                e=json.loads(l);need(e['uid'] not in seen_again,'ledger duplicate');seen_again.add(e['uid']);reasons[e['status']]+=1
                if e['status']=='candidate':roster[e['candidate_id']]=(e['candidate_body_sha256'],e['bytes'])
            need(seen_again==seen and all(counts[k]==v for k,v in reasons.items()),'ledger census')
        actual=set();size=0
        for sh in shards:
            raw=(tmp/sh['name']).read_bytes();need(H(raw)==sh['sha256'] and len(raw)==sh['bytes'],'shard hash')
            lines=raw.splitlines();need(len(lines)==sh['documents'],'shard count')
            for l in lines:
                d=json.loads(l);ident=d['id'];b=d['text'].encode()
                need(ident not in actual and roster.get(ident)==(H(b),len(b)),'body/ledger binding');actual.add(ident);size+=len(b)
        need(actual==set(roster)==doc_ids and size==counts['candidate_body_bytes'],'complete output roster')
        report={'schema':'sml.an-written-qa-candidates/v1','sources':[{'edition':n,'url':s[0],'catalog_url':s[1],'last_update':s[2],'archive_bytes':s[3],'archive_sha256':s[5]} for n,s in sorted(SOURCES.items())],'license_url':LICENSE,'counts':dict(counts),'per_edition':by_edition,'ledger_sha256':lp,'shards':shards,'rights_verified':False,'pii_verified':False,'history_verified':False,'truth_verified':False,'admitted':False,'training_started':False}
        body=enc(report)
        with (tmp/'receipt.json').open('xb') as f:f.write(body);f.flush();os.fsync(f.fileno())
        need(not out.exists() and not out.is_symlink(),'output appeared');os.rename(tmp,out)
        print(json.dumps({'receipt_sha256':H(body),'counts':dict(counts),'per_edition':by_edition,'shards':len(shards),'admitted':False},sort_keys=True))
    except BaseException:shutil.rmtree(tmp,ignore_errors=True);raise
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('an15',type=Path);p.add_argument('an16',type=Path);p.add_argument('out',type=Path);a=p.parse_args()
    stage({15:a.an15,16:a.an16},a.out)
