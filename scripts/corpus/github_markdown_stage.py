#!/usr/bin/env python3
"""Bounded immutable GitHub Markdown staging for corpus review, never admission.

Input files may be acquired explicitly from a frozen public GitHub locator or provided by an authorized reader. This adapter
checks raw SHA256 and Git blob identity, strips hidden translation comments
and whole-line mdBook include markers, preserves attribution and source
relations, and emits DataTrove-shaped JSONL + a source receipt. No implicit network,
HTML execution, private data acquisition, rights approval or training.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import tempfile
import urllib.request
from datatrove_rank_guard import canonical,digest
from datatrove_export_adapter import read_pinned,read_pinned_bytes,unique_pairs

MAX_DOCS=64
MAX_DOC=256*1024
MAX_TOTAL=8*1024*1024
TOKEN=re.compile(r'[A-Za-z0-9_.-]{1,128}\Z')
REPO=re.compile(r'[A-Za-z0-9_.-]{1,100}/[A-Za-z0-9_.-]{1,100}\Z')
SHA1=re.compile(r'[0-9a-f]{40}\Z')
SHA256=re.compile(r'[0-9a-f]{64}\Z')
PATH_PART=re.compile(r'[A-Za-z0-9_.-]{1,150}\Z')
MARKER=re.compile(r'^\s*\{\{#[^\n{}]+\}\}\s*$')


def clean_markdown(raw):
    text=raw.decode('utf-8','strict')
    out=[]; pos=0; removed=0
    while True:
        start=text.find('<!--',pos); bad=text.find('-->',pos)
        if bad!=-1 and (start==-1 or bad<start):raise ValueError('unmatched comment end')
        if start==-1:
            out.append(text[pos:]);break
        out.append(text[pos:start]);end=text.find('-->',start+4)
        if end==-1 or text.find('<!--',start+4,end)!=-1:raise ValueError('unclosed or nested comment')
        # Preserve text separation when a comment is between words, not just lines.
        out.append(' ');removed+=len(text[start:end+3].encode('utf-8'));pos=end+3
    lines=''.join(out).replace('\r\n','\n').splitlines();kept=[];markers=0
    for line in lines:
        if MARKER.fullmatch(line):markers+=1;continue
        kept.append(line.rstrip())
    text='\n'.join(kept).strip()+'\n'
    data=text.encode('utf-8')
    if len(data)<128 or len(data)>MAX_DOC or '\x00' in text or '<!--' in text or '-->' in text:
        raise ValueError('cleaned document bounds or malformed content')
    return text,removed,markers


def load_registry(registry,registry_sha):
    registry_raw=read_pinned(registry,registry_sha,MAX_DOC)
    rows=json.loads(registry_raw,object_pairs_hook=unique_pairs)
    if type(rows) is not list or not 1<=len(rows)<=MAX_DOCS:raise ValueError('registry count')
    required={'repo','rev','lang','prefix','copyright','path','id','blob','sha256','bytes','url','license_candidate','source_family','author_group','translation_group','rights_status'}
    seen=set();remaining=MAX_TOTAL
    for r in rows:
        if type(r) is not dict or set(r)!=required:raise ValueError('registry shape')
        if any(type(r[k]) is not str for k in required-{'bytes'}):raise ValueError('registry string fields')
        if not REPO.fullmatch(r['repo']) or not SHA1.fullmatch(r['rev']) or not SHA1.fullmatch(r['blob']) or not SHA1.fullmatch(r['copyright']) or not SHA256.fullmatch(r['sha256']):raise ValueError('source pins')
        if r['lang'] not in ('fr','en') or r['license_candidate'] not in ('MIT','Apache-2.0','CC0-1.0','CC-BY-4.0','LO-2.0') or r['rights_status']!='PENDING_INDEPENDENT_REVIEW':raise ValueError('source scope or no independently pending rights')
        for k in ('id','source_family','author_group','translation_group'):
            if not TOKEN.fullmatch(r[k]) or r[k] in ('.','..'): raise ValueError('unsafe identity')
        if r['id'] in seen: raise ValueError('duplicate identity')
        seen.add(r['id']);parts=r['path'].split('/')
        if not parts or any(not PATH_PART.fullmatch(x) or x in ('.','..') for x in parts) or not r['path'].endswith('.md') or not r['path'].startswith(r['prefix']+'/'):raise ValueError('source path')
        expected_url=f"https://github.com/{r['repo']}/blob/{r['rev']}/{r['path']}"
        if r['url']!=expected_url or type(r['bytes']) is not int or not 128<=r['bytes']<=min(remaining,MAX_DOC):raise ValueError('source URL/size')
        remaining-=r['bytes']
    return rows


def check_raw(r,raw):
    if len(raw)!=r['bytes'] or digest(raw)!=r['sha256'] or hashlib.sha1(f'blob {len(raw)}\0'.encode()+raw).hexdigest()!=r['blob']:
        raise ValueError('raw Git object identity')


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,*args,**kwargs):raise ValueError('source redirect refused')


def fetch_public_raw(url,expected_bytes):
    # URL is derived solely from an admitted immutable GitHub locator. No
    # authentication or cookie headers. No redirects, and a strict size cap.
    request=urllib.request.Request(url,headers={'User-Agent':'Memorithm-Corpus-Factory-R0'})
    opener=urllib.request.build_opener(NoRedirect())
    with opener.open(request,timeout=10) as response:
        if response.status!=200 or response.geturl()!=url:raise ValueError('unexpected source response')
        length=response.headers.get('Content-Length')
        if length is not None and int(length)!=expected_bytes:raise ValueError('response length')
        return response.read(expected_bytes+1)


def acquire(registry,registry_sha,out,fetch=fetch_public_raw):
    rows=load_registry(registry,registry_sha)
    if not out.is_absolute() or out.resolve()!=out or not out.parent.is_dir() or out.exists():raise ValueError('output alias/existing')
    target=Path(tempfile.mkdtemp(prefix='.markdown-acquire-',dir=out.parent));os.chmod(target,0o700)
    result=[]
    try:
        for r in rows:
            url=f"https://raw.githubusercontent.com/{r['repo']}/{r['rev']}/{r['path']}";raw=fetch(url,r['bytes']);check_raw(r,raw)
            (target/(r['id']+'.md')).write_bytes(raw)
            result.append({'id':r['id'],'url':url,'sha256':r['sha256'],'bytes':r['bytes'],'rights_status':'PENDING_INDEPENDENT_REVIEW'})
        (target/'acquisition-receipt.json').write_bytes(canonical({'schema':'SML_GITHUB_SOURCE_ACQUISITION_R0','registry_sha256':registry_sha,'records':result,'admitted':False})+b'\n')
        os.rename(target,out)
    except BaseException:
        # Preserve a still-private incomplete stage for inspection; never admit it.
        raise
    return result


def stage(root,registry,registry_sha,out):
    if not root.is_absolute() or root.resolve(strict=True)!=root or not root.is_dir():raise ValueError('root alias')
    if not out.is_absolute() or out.resolve()!=out or not out.parent.is_dir() or out.exists():raise ValueError('output alias/existing')
    if out==root or root in out.parents or out in root.parents:raise ValueError('input/output overlap')
    rows=load_registry(registry,registry_sha);fds=[];receipts=[];remaining=MAX_TOTAL
    for r in rows:
        expected_url=r['url']
        raw_path=root/(r['id']+'.md');raw=read_pinned_bytes(raw_path,r['sha256'],min(remaining,MAX_DOC))
        check_raw(r,raw)
        remaining-=len(raw);text,comments,markers=clean_markdown(raw)
        fds.append({'id':r['id'],'text':text,'media':[], 'metadata':{
            'source':r['repo'].replace('/','-'),'revision':r['rev'],'url':r['url'],
            'title':r['path'],'creator':r['author_group'],'author_group':r['author_group'],'source_family':r['source_family'],'translation_group':r['translation_group'],'language':r['lang'],'domain':'technical','license':r['license_candidate']}})
        receipts.append({'id':r['id'],'raw_sha256':r['sha256'],'raw_git_blob':r['blob'],
            'raw_bytes':len(raw),'clean_sha256':digest(text.encode()),'clean_bytes':len(text.encode()),'hidden_comment_bytes_removed':comments,'mdbook_marker_lines_removed':markers,'url':expected_url,'copyright_blob':r['copyright'],'rights_status':'PENDING_INDEPENDENT_REVIEW'})
    target=Path(tempfile.mkdtemp(prefix='.markdown-stage-',dir=out.parent));os.chmod(target,0o700)
    try:
        for lang in ('fr','en'):
            selected=[d for d in fds if d['metadata']['language']==lang]
            if selected:(target/f'{lang}.jsonl').write_bytes(b''.join(canonical(d)+b'\n' for d in selected))
        result={'schema':'SML_GITHUB_MARKDOWN_SOURCE_R0','registry_sha256':registry_sha,'records':receipts,'rights_review_minted':False,'admitted':False,'training_started':False}
        (target/'source-receipt.json').write_bytes(canonical(result)+b'\n')
        os.rename(target,out)
    except BaseException:
        # A private stage can be inspected; it never becomes a committed output.
        raise
    return result


def main():
    os.umask(0o077)
    import sys
    if len(sys.argv)>1 and sys.argv[1]=='--acquire':
        p=argparse.ArgumentParser(description='Explicit bounded public GitHub raw acquisition; no rights admission');p.add_argument('registry',type=Path);p.add_argument('registry_sha');p.add_argument('out',type=Path);a=p.parse_args(sys.argv[2:])
        try: result=acquire(a.registry,a.registry_sha,a.out)
        except (ValueError,OSError) as exc:p.exit(2,f'GITHUB_ACQUIRE_REFUSED: {exc}\n')
        print('GITHUB_ACQUIRE_UNREVIEWED_ONLY',len(result));return
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('root',type=Path);p.add_argument('registry',type=Path);p.add_argument('registry_sha');p.add_argument('out',type=Path);a=p.parse_args()
    try: result=stage(a.root,a.registry,a.registry_sha,a.out)
    except (ValueError,OSError) as exc:p.exit(2,f'GITHUB_MARKDOWN_REFUSED: {exc}\n')
    print('GITHUB_MARKDOWN_UNREVIEWED_ONLY',len(result['records']))

if __name__=='__main__':main()
