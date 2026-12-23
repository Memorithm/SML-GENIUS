"""Run a synthetic paired test against a separately pinned CPU reader image.
No user history, raw output export, training, gold IDs in prompts or network.
"""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile


def replay(exe, image, pin, version, mode, budget, src):
    command = [exe, "--" + version + "-read", image, pin, mode, "4", str(budget), src]
    proc = subprocess.run(command, capture_output=True, check=True, text=True)
    return [line.split("\t")[1:] for line in proc.stdout.splitlines()]


def keys(row):
    return {tuple(ref.split(":")[1:]) for ref in row[5].split(",") if ref}


def run(exe, image, pin):
    with open(image, "rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != pin:
            raise ValueError("unexpected image")
    with tempfile.TemporaryDirectory() as tmp:
        journal = Path(tmp) / "paired.in"
        with journal.open("x", encoding="utf-8") as out:
            for i in range(12):
                # The long neighbour must not evict the other session.
                name = ("mauve", "amethyst", "citron", "lemon")[i % 4]
                extra = "spare " * (15 + i)
                anchor = f"I sent my {name} parcel on March 2, 2024."
                other = f"I received my {name} parcel on March 7, 2024."
                question = f"How many days after I sent my {name} parcel did I receive my parcel?"
                lines = [(7, anchor), (7, extra + "finished."), (9, other)]
                if i % 2:
                    lines.reverse()
                for key, body in lines:
                    print("M", key, "2024/03/08 (Fri) 15:00 user " + body, sep="\t", file=out)
                print("Q", "-", question, sep="\t", file=out)
        for budget in (188, 512):
            off = replay(exe, image, pin, "a24", "off", budget, journal)
            prior = replay(exe, image, pin, "a24", "epa", budget, journal)
            new = replay(exe, image, pin, "a25", "epa", budget, journal)
            control = replay(exe, image, pin, "a25", "off", budget, journal)
            if len(off) != 12 or off != control:
                raise ValueError("baseline changed")
            lost = restored = extra = 0
            for base, old, current in zip(off, prior, new, strict=True):
                if len(keys(base)) != 2 or not keys(base) <= keys(current):
                    raise ValueError("lost required page")
                if int(current[1]) > budget or len(keys(current)) > 16:
                    raise ValueError("budget")
                lost += int(not keys(base) <= keys(old))
                restored += int(not keys(base) <= keys(old) and keys(base) <= keys(current))
                extra += int(len(keys(current)) > len(keys(base)))
            if (budget == 188 and not restored) or (budget == 512 and not extra):
                raise ValueError("test did not exercise both paths")
            print(f"bytes={budget} previous_evictions={lost} protected={restored} extended={extra}")


if __name__ == "__main__":
    run(*sys.argv[1:])
