#!/usr/bin/env python3
"""Actual native trainer read-only preflight at real minimum byte budgets."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

BIN=Path(sys.argv[1]).resolve(strict=True)
H=lambda b:hashlib.sha256(b).hexdigest()
S=lambda p:H(p.read_bytes())
with tempfile.TemporaryDirectory(prefix="sml-catalog-native-cli-") as td:
    p=Path(td);data=p/"data";data.mkdir()
    headers="role\tpath\tbytes\tsha256\trights_review\n";docs=[]
    for i in range(34):
        role="TRAIN" if i<32 else "DEV";name=f"{role.lower()}-{i:02}.txt"
        pattern=f"authored catalog witness document {i:04d} for synthetic byte budget comparison. ".encode()
        n=2*1024*1024;payload=(pattern*(n//len(pattern)+1))[:n]
        (data/name).write_bytes(payload);docs.append(f"{role}\t{name}\t{n}\t{H(payload)}\tOWNED_REVIEWED\n")
    shards=[]
    for i in range(4):
        d=p/f"shard-{i:02}.tsv"
        d.write_text(headers+"".join(docs[i*8:(i+1)*8])+(docs[32] if i==0 else docs[33] if i==3 else ""))
        shards.append(d)
    catalog=p/"catalog.tsv"
    def freeze():
        catalog.write_text("SML_NATIVE_MANIFEST_CATALOG_V1\nshard\tsha256\n"+"".join(f"{d.name}\t{S(d)}\n" for d in shards))
        return S(catalog)
    def run(pin,ok):
        r=subprocess.run([str(BIN),"--verify-corpus-catalog-v1",str(data),str(catalog),pin],text=True,capture_output=True,timeout=60)
        assert (r.returncode==0)==ok,(r.returncode,r.stdout,r.stderr)
        return r.stdout+r.stderr
    pin=freeze();out=run(pin,True)
    assert "train_files=32 train_bytes=67108864 dev_files=2 dev_bytes=4194304 test=UNOPENED model_opened=false training_started=false" in out
    assert "pin differs" in run("a"*64,False)
    first=data/"train-00.txt";raw=first.read_bytes();first.write_bytes(b"Z"+raw[1:])
    assert "SHA256 changed" in run(pin,False);first.write_bytes(raw)
    s=shards[1];old=s.read_text();s.write_text(old.replace(docs[8],docs[0]))
    assert "duplicate path or content across catalog" in run(freeze(),False);s.write_text(old)
    s.write_text(old.replace("TRAIN\ttrain-08.txt","TEST\tnot-opened.txt",1))
    assert "invalid document role" in run(freeze(),False);s.write_text(old)
    assert not (p/"model").exists() and len(list(data.iterdir()))==34
    print(out.strip())
    print("CATALOG_NATIVE_SYNTHETIC_68M_OK negative_controls=4 training_started=false")
