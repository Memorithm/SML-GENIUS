#!/usr/bin/env python3
"""Original hand-authored smoke fixture; not a natural-corpus qualification."""
import collections, csv, hashlib, json, pathlib, subprocess, sys, tempfile, shutil
P=pathlib.Path(sys.argv[1]).resolve();docs=[]
ADAPTER=pathlib.Path(__file__).with_name("datatrove_export_adapter.py")
def add(cohort,id,expected,text):docs.append((cohort,id,expected,text))
fdev=[
"Le programme traite les enregistrements un par un afin de limiter sa consommation de mémoire. Lorsque le tampon est plein, il écrit les données sur le disque puis libère la place disponible. Le journal conserve la position du dernier bloc validé. Après une coupure, la reprise vérifie cette position avant de relire les données restantes. Cette méthode permet de traiter des fichiers volumineux sans charger tout le contenu en mémoire.",
"Pour mesurer correctement les performances du serveur, nous devons distinguer le temps de préparation du temps de calcul. Une première exécution peut provoquer des lectures supplémentaires que les suivantes ne reproduisent pas. Il est donc préférable de conserver plusieurs mesures, de décrire la charge utilisée et de comparer les médianes sans dissimuler les valeurs extrêmes. Le résultat doit aussi préciser la quantité de mémoire mobilisée pendant le traitement.",
"La fonction vérifie la cohérence du fichier avant de transmettre les informations au moteur. Si une valeur manque, elle signale explicitement l'erreur au lieu de choisir une valeur supposée correcte. Cette précaution évite de masquer un défaut dans les données originales. Les résultats sont ensuite enregistrés avec leur version et leur empreinte afin de permettre une comparaison exacte après une modification du logiciel.",
"Le circuit comporte plusieurs entrées qui peuvent changer indépendamment. Pour vérifier son comportement, on fixe d'abord les valeurs initiales et on modifie une seule entrée. On observe ensuite les sorties à chaque étape. La comparaison doit porter sur les mêmes conditions d'expérience. Si les deux circuits produisent une réponse différente, le rapport précise la configuration et le moment exact où apparaît cette différence."
]
edev=[
"The application processes each record in a bounded buffer so that its memory consumption remains predictable. Once the buffer reaches its capacity, the writer commits the contents to disk and releases the allocated space. A progress journal tracks the most recent validated block. If the process is interrupted, the next run checks that position before opening the remaining input. This avoids loading the entire dataset into memory.",
"A benchmark should distinguish the cost of preparing a workload from the time spent executing the actual calculation. The first request may trigger additional disk reads that subsequent requests do not need. We should collect several measurements under the same conditions, retain the original observations and report both the median and the upper tail. The report should also describe the amount of data and memory used by the process.",
"Before forwarding the information to the execution engine, the reader checks that the file has a valid structure and the expected digest. Missing fields are reported explicitly instead of being assigned guessed values. That decision prevents a corrupted source from becoming a seemingly correct result. Each successful output is accompanied by its version and an integrity receipt, allowing independent comparisons after the implementation has changed.",
"The logic network has multiple input coordinates that can change independently. To inspect its behavior, establish a fixed initial state and change a single coordinate. Record every output at the next transition before proceeding to later steps. The reference and candidate must receive the same inputs and use the same evaluation budget. Any mismatch should identify the affected coordinate and the first transition at which it became observable."
]
fheld=[
"Une sauvegarde fiable ne se résume pas à la présence d'un fichier sur un support. Il faut également être capable de vérifier le contenu ainsi que les conditions dans lesquelles il a été écrit. Nous conservons donc un manifeste séparé qui décrit les fichiers et leurs empreintes. Avant de restaurer un état, le logiciel compare les informations disponibles à ce manifeste. Toute divergence empêche la restauration automatique.",
"Dans un réseau de capteurs, certaines mesures arrivent avec un léger retard. Le système doit distinguer l'heure réelle de la mesure de l'heure à laquelle le message est reçu. Sans cette distinction, une donnée ancienne pourrait être interprétée comme une observation récente. Pour chaque série, nous enregistrons la provenance des échantillons, leur qualité et les éventuelles valeurs manquantes avant de calculer les statistiques utiles.",
"L'interface de programmation sépare la validation des paramètres et le lancement des opérations. Le client reçoit d'abord la liste des opérations disponibles et les limites qui s'appliquent à chacune. Lorsqu'une demande dépasse les ressources autorisées, elle est refusée sans modifier l'état du serveur. Le service peut alors traiter une autre demande en toute sécurité, même si la précédente a échoué de manière inattendue.",
"Les données utilisées pour améliorer un modèle ne doivent pas contenir les réponses réservées à son évaluation. Pour réduire le risque de contamination, nous regroupons les documents issus d'une même source et leurs traductions avant de choisir les partitions. Les versions précédentes restent consultables, mais aucun changement tardif ne peut déplacer discrètement un exemple déjà publié. Le nouveau corpus possède son propre manifeste et sa propre date de validation."
]
eheld=[
"A reliable backup involves more than creating a file on another disk. The recovery procedure must also verify the contents and the conditions under which they were written. We keep a separate manifest describing every file and its expected digest. Before recovering an earlier state, the software compares the available information against that manifest. Any mismatch prevents automatic recovery and is recorded as a reason for the refusal.",
"In a sensor network, measurements can arrive later than expected. The receiver must separate the time of the measurement from the time when the message was delivered. Otherwise an old reading might be interpreted as a recent observation. For each sequence we retain the source of every sample, the recorded quality indicators, and information about missing values before we compute the statistics needed by the application.",
"The programming interface separates checking the request parameters from starting the operation. Clients initially receive a list of the available actions and the resource limits associated with each action. If a request would exceed those limits, the service refuses it without changing its state. This allows another client to proceed safely even when an earlier request fails unexpectedly or is stopped by the operator.",
"Training material must not contain answers reserved for an independent evaluation. We reduce contamination risk by grouping documents from the same source together with their translations before choosing the partitions. Previous dataset versions remain accessible, but a newly discovered relation cannot silently move an example that was already published. A successor dataset has its own manifest, evidence of review, and a separate date of admission."
]
for co,fs,es in [('DEV',fdev,edev),('HELD_BACK_SYNTHETIC',fheld,eheld)]:
 for i,t in enumerate(fs):add(co,f'{co}-fr{i}','Fr',t)
 for i,t in enumerate(es):add(co,f'{co}-en{i}','En',t)
 add(co,f'{co}-fr-fence','Fr',fs[0]+"\n```rust\nlet english_comment = \"we calculate the buffer and process the messages\";\n"*1+"fn main() { println!(\"done\"); }\n```\n"+fs[1])
 add(co,f'{co}-en-fence','En',es[0]+"\n~~~text\nLe document mélange plusieurs phrases écrites en français mais le moteur doit retirer ce bloc.\n~~~\n"+es[1])
 add(co,f'{co}-mixed','Mixed',fs[2]+'\n\n'+es[2])
 add(co,f'{co}-mixed-dominant','Mixed',fs[1]+' '+fs[3]+'\n\n'+es[3])
 add(co,f'{co}-code','CodeOnly',('```rust\n'+''.join(f'let local_buffer_{i} = source.read_record({i});\n' for i in range(50))+'```\n'))
 add(co,f'{co}-malformed','Malformed',es[2]+'\n```rust\nlet x = 1;\n')
 add(co,f'{co}-short','Unknown','service port connexion status')
 add(co,f'{co}-logs','Unknown','\n'.join(f'2026-01-01T10:00:{i:02} INFO cache_node_{i} result=ok duration=12ms' for i in range(35)))
 add(co,f'{co}-random','Unknown',' '.join(hashlib.sha256((co+str(i)).encode()).hexdigest()[:10] for i in range(90)))
others=[
('DEV','es','El sistema conserva una copia de los datos antes de realizar cualquier modificación. Cuando termina el proceso, el operador revisa los resultados y comprueba que las cifras coinciden con las observaciones iniciales. Si aparece una diferencia, se registra el motivo y se detiene la publicación. Esta forma de trabajo permite recuperar la versión anterior sin perder los registros que explican lo ocurrido durante la ejecución.'),
('DEV','de','Das Programm speichert die Ergebnisse in einer eigenen Datei und prüft anschließend, ob der Inhalt vollständig ist. Wenn beim Schreiben ein Fehler auftritt, wird die bisherige Version nicht überschrieben. Die Mitarbeiter können den Vorgang später anhand des Berichts nachvollziehen. Dadurch bleibt die Herkunft jeder Information erkennbar, auch wenn mehrere Berechnungen nacheinander ausgeführt wurden und sich die verfügbaren Daten während der Arbeit geändert haben.'),
('HELD_BACK_SYNTHETIC','it','Il sistema raccoglie le informazioni in un registro separato e controlla che ogni elemento sia associato alla propria fonte. Prima di pubblicare un risultato, verifica che tutti i documenti richiesti siano disponibili. In caso di errore, interrompe il processo e conserva la versione precedente. L’operatore può così riprendere il lavoro senza dover ripetere tutte le operazioni già completate durante la fase iniziale.'),
('HELD_BACK_SYNTHETIC','pt','O programa recebe os dados de diversas fontes e verifica se os documentos contêm as informações necessárias. Quando encontra um valor incorreto, interrompe o processamento e guarda a descrição do problema num relatório separado. A versão anterior permanece disponível até que a nova versão seja confirmada. Desta forma, o utilizador consegue recuperar os resultados existentes sem perder os registos das operações efetuadas anteriormente.')]
for co,id,t in others:add(co,co+'-'+id,'Other',t)

with tempfile.TemporaryDirectory(prefix='sml-lid-native-fixture-') as td:
 root=pathlib.Path(td);shard=root/'fixture.jsonl';stage=root/'candidates';out=root/'observation';fixture=[];labels={}
 for co,id,expected,text in docs:
  # Native R0 candidate body floor; pad only short/negative test fixtures, not the classifier view.
  while len(text.encode())<128:text+=' '
  lang={'Fr':'fr','En':'en','Mixed':'mixed','Other':'other','Unknown':'unknown','CodeOnly':'code','Malformed':'malformed'}[expected];labels[id]=(co,expected)
  fixture.append({'id':id,'text':text,'media':[],'metadata':{'source':'authored-fixture','revision':'d'*40,'url':'https://example.invalid/'+id,'title':id,'creator':'Authored fixture','author_group':'author-'+co,'source_family':'fixture-'+co,'translation_group':id,'language':lang,'domain':'synthetic','license':'CC0-1.0'}})
 shard.write_text(''.join(json.dumps(x,ensure_ascii=False)+'\n' for x in fixture));h=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
 subprocess.run([sys.executable,'-B',str(ADAPTER),'--shard',str(shard),h(shard),'--out',str(stage)],check=True,capture_output=True,timeout=15)
 table=stage/'candidates.tsv';pin=h(table)
 def command(rootx,pinx,dest,rows=100,cap=1048576,ok=True):
  p=subprocess.run([str(P),'check',str(rootx),pinx,str(dest),str(rows),str(cap)],text=True,capture_output=True,timeout=30);assert (p.returncode==0)==ok,(p.returncode,p.stdout,p.stderr);assert dest.exists()==ok;return p.stdout+p.stderr
 command(stage,pin,out);rows=list(csv.DictReader((out/'observations.tsv').open(),delimiter='\t'));assert len(rows)==len(labels)==38
 counts=collections.Counter();
 for x in rows:
  co,expected=labels[x['document']];counts[co,'docs']+=1;counts[co,'exact']+=x['guarded_verdict']==expected;counts[co,'matched']+=x['status']=='LANGUAGE_MATCH_PENDING_RIGHTS_AND_DOMAIN';counts[co,'false_target']+=x['guarded_verdict'] in ('Fr','En') and expected not in ('Fr','En')
 for co in ('DEV','HELD_BACK_SYNTHETIC'):assert counts[co,'docs']==19 and counts[co,'exact']==19 and counts[co,'matched']==10 and counts[co,'false_target']==0
 receipt=dict(l.split('\t') for l in (out/'receipt.tsv').read_text().splitlines());assert receipt['input_sha256']==pin and receipt['observations_sha256']==h(out/'observations.tsv') and receipt['rights_admitted']==receipt['split_admitted']==receipt['training_started']=='false';assert not (out/'native-manifest.tsv').exists() and not (stage/'reviews.tsv').exists()
 copy=root/'copy';shutil.copytree(stage,copy);first=list(csv.DictReader((copy/'candidates.tsv').open(),delimiter='\t'))[0];body=copy/first['path'];data=body.read_bytes();body.write_bytes(data+b'x');assert 'pin mismatch' in command(copy,'a'*64,root/'reject-pin',ok=False);assert 'bounded input exceeded' in command(copy,pin,root/'reject-body',ok=False);body.write_bytes(data)
 assert 'body budget' in command(copy,pin,root/'reject-cap',cap=128,ok=False);assert 'row limit' in command(copy,pin,root/'reject-rowcap',rows=1,ok=False)
 body.unlink();body.symlink_to(stage/first['path']);assert 'alias' in command(copy,pin,root/'reject-alias',ok=False);body.unlink();body.write_bytes(data)
 t=copy/'candidates.tsv';old=t.read_bytes();t.write_bytes(old+old.splitlines(keepends=True)[1]);assert 'duplicate' in command(copy,h(t),root/'reject-duplicate',ok=False)
 print('CORPUS_R3_NATIVE_LID_SYNTHETIC_OK authored_documents=38 target_correct=20 exact_verdicts=38 false_target=0 negative_guards=6 no_admission=true')
