"""Score immutable A1 predictions only. Never train or select thresholds."""
from collections import Counter, defaultdict
from pathlib import Path
import runpy
import hashlib


def sha(data):
    return hashlib.sha256(data).hexdigest()


ROOT = Path(__file__).resolve().parent
prior = runpy.run_path(str(ROOT / "review_diagnosis.py"))
manifest, checked = prior["manifest"], prior["checked"]
TRACE = "cacd0313ab9acfd1893020268ff39de27904f9cbe32c104c7107548c1a85c9a5"
NEW = ("a1-wanli-en", "a1-wanli-fr")


def count(c, y, a, b):
    c["n"] += 1
    c["full"] += a == y
    c["a1"] += b == y
    c["gain"] += a != y == b
    c["loss"] += a == y != b
    c["firm"] += b != 1
    c["right"] += b != 1 and b == y


def require(test):
    if not test:
        raise ValueError("unverified A1 review")


def fields(line):
    return dict(word.split("=", 1) for word in line.split())


def frozen():
    log = Path("inference.log").read_text().splitlines()
    fit, = [fields(line) for line in log if line.startswith("fit=a1 ")]
    require(fit["source"] == sha((ROOT / "a1.sha256").read_bytes()))
    require(len(checked("a1.bin", fit["pin"])) == int(fit["bytes"]))
    require(log[-1].startswith("frozen=28 pairs=565470 "))
    outputs = {}
    for line in log:
        if line.startswith("sealed="):
            item = fields(line)
            name = item["sealed"]
            require(name not in outputs and name in (*NEW, "diagnosis", *history()))
            data = checked(name + ".a1", item["sha256"])
            require(len(data) == 2*int(item["n"]) and max(data) <= 2)
            outputs[name] = data
    require(len(outputs) == 28 and sum(map(len, outputs.values())) == 2*565470)
    require(sha(outputs["diagnosis"][::2]) == TRACE)
    return outputs


def history():
    return {f.removesuffix(".proofs"): pin for f,pin in manifest("previous-passage").items()}


def review():
    outputs = frozen()
    pins = {}
    for name in ("corpora", "extra", "paired", "abstention", "evidence", "diagnosis", "a1"):
        pins.update(manifest(name))
    groups = defaultdict(Counter)
    old = history()
    for name,data in outputs.items():
        diag = name == "diagnosis"
        if diag:
            meta = checked("diagnosis.meta", pins["diagnosis.meta"]).decode().splitlines()
            labels = [r.split("\t")[3] for r in meta]
        else:
            labels = checked(name+".gold", pins[name+".gold"]).splitlines()
        if name in old:
            former = checked(name+".proofs", old[name]).splitlines()
            require(len(former)==len(labels))
        for i,(label,a,b) in enumerate(zip(labels, data[::2], data[1::2], strict=True)):
            y = int(label)
            ids = [name]
            if name in old:
                require(a == int(former[i].split(b"\t",1)[0]))
                ids.append("retention")
                if name.startswith("hans-"):
                    require(y in (0,1))
                    a,b = min(1,a), min(1,b)
                    ids.append("hans")
                if name.startswith("diag-"):
                    ids.append("industry")
            elif diag:
                _,lang,family,*_ = meta[i].split("\t")
                ids.extend(["diagnosis-"+lang, "diagnosis-"+family, f"diagnosis-{lang}-{y}"])
            else:
                ids.extend(["new",f"{name}-{y}"])
            require(y in (0,1,2))
            for k in ids:
                count(groups[k], y, a, b)
    require((groups["retention"]["n"],groups["retention"]["full"]) == (563380,267187))
    require(groups["diagnosis"]["full"]==32 and groups["new"]["n"]==2000)
    require(groups["hans"]["n"]==30000 and groups["industry"]["n"]==60)
    for k,c in sorted(groups.items()):
        require(c["full"]+c["gain"]-c["loss"]==c["a1"])
        if k.startswith("hans") or k=="retention":
            del c["firm"], c["right"]
        print("panel="+k, *(f"{name}={v}" for name,v in c.items()))
    print("parity=exact reference=1297 weights=frozen qualified=0 promotion=none")


if __name__ == "__main__":
    review()
