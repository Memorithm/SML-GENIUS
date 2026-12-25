import datetime, gzip, io, json, os, tarfile, tempfile, unittest
from pathlib import Path, PurePosixPath
import xml.etree.ElementTree as ET
import legi_versioned_stage as l
import native_candidate_catalog as n

V='20261225-201430'
A=datetime.date(2026,12,25)
F='LEGITEXT000000000001'
BODY='Texte synthétique de contrôle. '+('Le dossier contient une règle et des conditions distinctes. '*4)

def article(i,start,end,state='VIGUEUR',number=None,body=BODY,family=F):
    ident=f'LEGIARTI{i:012}'
    root=ET.Element('ARTICLE');meta=ET.SubElement(root,'META');common=ET.SubElement(meta,'META_COMMUN')
    for k,v in (('ID',ident),('ORIGINE','LEGI')):ET.SubElement(common,k).text=v
    special=ET.SubElement(meta,'META_SPEC');fields=ET.SubElement(special,'META_ARTICLE')
    for k,v in (('NUM',number or str(i)),('ETAT',state),('DATE_DEBUT',start),('DATE_FIN',end)):ET.SubElement(fields,k).text=v
    text=ET.SubElement(ET.SubElement(root,'CONTEXTE'),'TEXTE',cid=family)
    ET.SubElement(ET.SubElement(ET.SubElement(root,'BLOC_TEXTUEL'),'CONTENU'),'p').text=body
    return f'{V}/legi/{family}/article/{ident}.xml',ET.tostring(root,encoding='utf-8'),len(' '.join(body.split()).encode())

def pack(rows,extra=None):
    b=io.BytesIO()
    with tarfile.open(fileobj=b,mode='w') as t:
        for path,raw,_ in rows:
            info=tarfile.TarInfo(path);info.size=len(raw);t.addfile(info,io.BytesIO(raw))
        if extra is not None:t.addfile(extra)
    return gzip.compress(b.getvalue(),mtime=0)

def receipt(data,rows,states):
    unique_body=len({x[2] for x in rows}) # fixture body lengths distinguish exact bodies below
    return {'schema':'remoteops.sml-legi-catalogue-pilot/v1','pilot_only':True,'source_downloaded':True,'source_url':l.SOURCE.format(V),'source_version':V,'source_sha256':l.H(data),'archive_bytes':len(data),'licence_catalogue':l.CATALOGUE,'catalogue_licence':'Licence Ouverte / Open Licence','admitted':False,'training_started':False,'rights_verified':False,'pii_checked':False,'seen_checked':False,'archive_extracted':False,'content_exported':False,'archive_members':len(rows),'expanded_bytes':sum(len(x[1]) for x in rows),'xml_root_counts':{'ARTICLE':len(rows)},'versioned_articles':len(rows),'document_families':1,'article_states':states,'body_bytes':sum(x[2] for x in rows),'body_child_elements':len(rows),'unique_normalized_bodies':unique_body,'exact_duplicate_bodies':len(rows)-unique_body}

class LEGI(unittest.TestCase):
    def fixture(self):
        rows=[article(1,'2026-01-01','2026-12-26','MODIFIE'),article(2,'2026-12-26','2999-01-01',body=BODY+' Futur.'),article(3,'2001-01-01','2026-12-25','MODIFIE',body=BODY+' Ancien.'),article(4,'2026-01-01','2999-01-01',body='Court.')]
        data=pack(rows);r=receipt(data,rows,{'VIGUEUR':2,'MODIFIE':2});return data,r,rows
    def write(self,root,data,r):
        a=root/'archive.gz';p=root/'source.json';a.write_bytes(data);p.write_bytes(l.canonical(r));a.chmod(0o600);p.chmod(0o600);return a,p,l.H(p.read_bytes())
    def test_exact_temporal_stage_and_native_roster(self):
        data,r,_=self.fixture()
        with tempfile.TemporaryDirectory() as t:
            root=Path(t);a,p,pin=self.write(root,data,r);out=root/'out';x=l.stage(a,l.H(data),p,pin,out)
            self.assertEqual(x['counts']['future'],1);self.assertEqual(x['counts']['expired'],1);self.assertEqual(x['counts']['short_body'],1);self.assertEqual(x['candidate_documents'],1);self.assertFalse(x['admitted']);self.assertFalse(x['history_verified'])
            c=out/'receipt.json';roster,body=n.roster_parts('legi-versioned',out,c,n.json_hash(c));self.assertEqual(len(roster),1);self.assertEqual(body,len(' '.join(BODY.split()).encode()))
            self.assertEqual(l.stage(a,l.H(data),p,pin,root/'replay'),x)
            with self.assertRaises(ValueError):l.stage(a,l.H(data),p,pin,out)
            with self.assertRaises(ValueError):l.stage(a,'a'*64,p,pin,root/'bad')
            # Re-pin a forged shard and its receipt: ledger still binds source content and validity.
            shard=out/'candidate-00000.jsonl';v=json.loads(shard.read_text());v['metadata']['valid_from']='2025-01-01';raw=l.canonical(v);shard.write_bytes(raw);x['shards'][0].update(sha256=l.H(raw),bytes=len(raw));c.write_bytes(l.canonical(x))
            with self.assertRaises(ValueError):n.roster_parts('legi-versioned',out,c,n.json_hash(c))
    def test_temporal_and_overlap_refusals(self):
        path,raw,_=article(7,'2026-12-26','2999-01-01');row,_=l.article(l.xml(raw),PurePosixPath(path),A);self.assertEqual(row['status'],'future')
        path,raw,_=article(7,'2026-12-26','2026-12-25');
        with self.assertRaises(ValueError):l.article(l.xml(raw),PurePosixPath(path),A)
        rows=[article(1,'2026-01-01','2999-01-01',number='7'),article(2,'2026-02-01','2999-01-01',number='7',body=BODY+' Autre.')];data=pack(rows);r=receipt(data,rows,{'VIGUEUR':2});records,_=l.scan(data,r,A);self.assertEqual({x[0]['status'] for x in records.values()},{'ambiguous_current_versions'})
    def test_archives_and_receipt_fail_closed(self):
        data,r,rows=self.fixture();bad=tarfile.TarInfo('../evil');bad.type=tarfile.SYMTYPE;bad.linkname='/etc/passwd';blob=pack(rows,bad);r.update(source_sha256=l.H(blob),archive_bytes=len(blob));
        with self.assertRaises(ValueError):l.scan(blob,r,A)
        with self.assertRaises(ValueError):l.xml(b'<!DOCTYPE ARTICLE [<!ENTITY x "bad">]><ARTICLE>&x;</ARTICLE>')
        data,r,_=self.fixture();r['rights_verified']=True
        with self.assertRaises(ValueError):l.receipt(l.canonical(r))
    def test_catalogue_profile_separation(self):
        n.require_profile([('legi-versioned',None,'a')],'french-legi-versioned-pilot-v1')
        with self.assertRaises(ValueError):n.require_profile([('legi-versioned',None,'a')],'bilingual-base-v1')

if __name__=='__main__':unittest.main()
