"""Private offline evaluation inputs. No answer text or evidence keys in prompts."""
from pathlib import Path
import hashlib, json, sys, unicodedata
mem, hans, out = map(Path, sys.argv[1:])
out.mkdir(mode=0o700)
def pin(p):
    with open(p,"rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()
raw, = (mem/"data").glob("xiao*json")
assert pin(raw)=="d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442"
def clean(s):
    return ' '.join(''.join(' ' if unicodedata.category(x)=='Cc' else x for x in s).replace('=','≡').split())
with (out/"long.in").open("w") as a,(out/"long.oracle").open("w") as b,(out/"long.gold").open("w") as g:
    for j,d in enumerate(json.load(open(raw))):
        abstain=d["question_id"].endswith("_abs")
        for i,(date,s) in enumerate(zip(d["haystack_dates"],d["haystack_sessions"],strict=True)):
            for turn in s:
                line=f"M\t{i}\t{clean(date)} {turn['role']} {clean(turn['content'])} ."
                print(line,file=a)
                if turn.get("has_answer") and not abstain:
                    print(line,file=b)
        for f in (a,b): print("Q",j,clean(d["question"]),sep="\t",file=f)
        print(json.dumps(["absent" if abstain else d['question_type'],d["answer"]]),file=g)
assert j==499 and pin(out/"long.in")==pin(mem/"a9/blind.txt")
posit=Path(__file__).resolve().parents[1]/"posit"
pins={s.split()[1]:s.split()[0] for s in (posit/"corpora.sha256").read_text().splitlines() if s.strip()}
with (out/"nli.in").open('w') as f,(out/"nli.gold").open('w') as g:
    def pair(name,p,h,y):
        print(f"M\t0\t{p}\nN\t0\t{h}",file=f)
        print(json.dumps([name,int(y)]),file=g)
    for k in ["lexical_overlap","subsequence","constituent"]:
        files=[hans/f"hans-{k}.{suffix}" for suffix in ("input","gold")]
        assert all(pin(p)==pins[p.name] for p in files)
        for x,y in zip(*map(open,files),strict=True):pair("hans-"+k,*x.strip().split("\t"),y)
    for i,line in enumerate((posit/"industrial.tsv").read_text().splitlines()):
        kind,p,*hs=line.split("\t")
        assert len(hs)==3
        for y,h in enumerate(hs):pair("industry-"+["en","fr"][i%2]+"-"+kind,p,h,y)
