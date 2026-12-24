#!/usr/bin/env python3
"""Independent exact recall witness: one true pair missing, one false proposal."""
import hashlib,pathlib,tempfile,subprocess,sys
P=pathlib.Path(sys.argv[1]).resolve();h=lambda b:hashlib.sha256(b).hexdigest();id=lambda x:h(b'SML_CORPUS_INDEX_KEY_V1\0\x00'+x.encode())
with tempfile.TemporaryDirectory(prefix='corpus-oracle-') as td:
 r=pathlib.Path(td);root=r/'candidates';root.mkdir();seq=[f'terme{i:03}' for i in range(28)];heads='document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense\n';rows=[]
 for x,j in zip('abc',(0,2,4)):
  b=' '.join(seq[j:j+24]).encode();p=root/(x+'.txt');p.write_bytes(b);rows.append('\t'.join([x,p.name,str(len(b)),h(b),'fixture','d'*40,'https://example.invalid/'+x,x,'fixture',x,x,x,'fr','technical','CC0-1.0'])+'\n')
 table=root/'candidates.tsv';table.write_text(heads+''.join(rows));props=r/'proposals.tsv';pairs=sorted(tuple(sorted((id(a),id(b)))) for a,b in [('a','b'),('a','c')]);props.write_text('left_document_sha256\tright_document_sha256\n'+''.join(a+'\t'+b+'\n' for a,b in pairs));out=r/'exact.tsv'
 p=subprocess.run([str(P),str(root),h(table.read_bytes()),str(props),h(props.read_bytes()),str(out)],capture_output=True,text=True,timeout=30);assert p.returncode==0,p.stderr;assert 'exact_positive=2 minhash_candidates=2 found=1 missed=1' in p.stdout;truth={tuple(l.split('\t')) for l in out.read_text().splitlines()[1:]};assert truth=={tuple(sorted((id('a'),id('b')))),tuple(sorted((id('b'),id('c'))))};print(p.stdout.strip());print('CORPUS_R3_EXACT_ORACLE_NEGATIVE_OK')
