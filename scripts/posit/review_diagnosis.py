"""Score immutable #1297 outputs after inference. No model or fitting here."""
from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import Path
import re
import runpy

ROOT = Path(__file__).resolve().parent
P = runpy.run_path(str(ROOT / "prepare_diagnosis.py"))


def manifest(name):
    return {entry: pin for pin, entry in (line.split("  ") for line in
            (ROOT / (name + ".sha256")).read_text().splitlines())}


def checked(path, expected):
    data = Path(path).read_bytes()
    if sha256(data).hexdigest() != expected:
        raise ValueError(f"unverified {path}")
    return data


def sealed():
    receipt = {}
    for line in Path("inference.log").read_text().splitlines():
        if line.startswith("sealed="):
            fields = dict(v.split("=") for v in line.split())
            name = fields["sealed"]
            if name in receipt:
                raise ValueError("duplicate panel")
            receipt[name] = (int(fields["n"]), int(fields["bytes"]), fields["sha256"])
    expected = {p.removesuffix(".proofs") for p in manifest("previous-passage")}
    if receipt.keys() != expected | {"diagnosis"} or len(receipt) != 26:
        raise ValueError("incomplete prediction set")
    outputs = {}
    for name, (n, size, pin) in receipt.items():
        data = checked(name + ".verdicts", pin)
        if n == 0 or len(data) != size or size != n * (16 if name == "diagnosis" else 2):
            raise ValueError("truncated predictions")
        outputs[name] = data
    return outputs


def paired(c, y, a, b, supplied=None):
    c["n"] += 1
    modes = {"ref": a, "auto": b}
    if supplied is not None:
        modes["given"] = supplied
    for mode, value in modes.items():
        c[mode] += value == y
        c[mode + "_firm"] += value != 1
        c[mode + "_right"] += value != 1 and value == y
    for i, j in (("ref", "auto"), ("ref", "given"), ("auto", "given")):
        if j in modes:
            c[i + "_" + j + "_gain"] += modes[i] != y and modes[j] == y
            c[i + "_" + j + "_loss"] += modes[i] == y and modes[j] != y


def decode(raw):
    if not re.fullmatch(r"[012]{2}[123][012]{3}(?:[012]{2}[123]){3}", raw):
        raise ValueError("bad diagnostic row")
    ref, auto, chosen, *rest = map(int, raw)
    single = [None] + rest[:3]
    erased = [None] + [rest[j:j+3] for j in (3, 6, 9)]
    if auto != single[chosen] or any(sel == i or out != single[sel]
            for i, (_, out, sel) in enumerate(erased[1:], 1)):
        raise ValueError("different results for the same passage")
    return ref, auto, chosen, single, erased


def add(c, y, focal, ctrl, record):
    a, b, idx, singles, erased = record
    g = singles[focal]
    paired(c, y, a, b, g)
    # First failing step. Also report whether a supplied passage would repair a miss.
    missing, found = y == 1, idx == focal
    c["absent"] += missing
    c["unsupported"] += missing and b != 1
    c["retrieved"] += not missing and found
    c["missed"] += not missing and not found
    c["lucky"] += not missing and not found and b == y
    c["search_error"] += not missing and not found and b != y
    c["repaired"] += not missing and not found and b != y and g == y
    c["misread"] += not missing and found and b != y
    c["grounded"] += not missing and found and b == y
    c["given_wrong_present"] += not missing and g != y
    c["given_unsupported"] += missing and g != 1
    for j, mode in enumerate(("ref", "auto")):
        before = (a, b)[j]
        drop, keep = erased[focal][j], erased[ctrl][j]
        c[mode + "_drop_unknown"] += drop == 1
        c[mode + "_ctrl_correct"] += keep == y
        c[mode + "_ctrl_changed"] += before != keep
        c[mode + "_ctrl_loss"] += before == y and keep != y
        c[mode + "_ctrl_gain"] += before != y and keep == y
        c[mode + "_correct_present"] += not missing and before == y
        c[mode + "_strict"] += not missing and before == y and drop == 1 and keep == y
        c[mode + "_drop_flip"] += not missing and before == y and drop == 1
        c[mode + "_ctrl_flip"] += not missing and before == y and keep == 1
        c[mode + "_unchanged_absent"] += missing and before == keep == drop == 1


def print_rows(prefix, data):
    for name, c in sorted(data.items()):
        if "misread" in c and (c["unsupported"] + c["search_error"] + c["misread"] != c["n"] - c["auto"]
                or c["absent"] + c["missed"] + c["retrieved"] != c["n"]):
            raise ValueError("non-exhaustive diagnosis")
        print(prefix + "=" + name, *(f"{k}={v}" for k, v in c.items()))


def review(outputs):
    panels = defaultdict(Counter)
    examples = list(P["consensus"]())
    for example, row in zip(examples, outputs["diagnosis"].decode().splitlines(), strict=True):
        name, lang, family, y, focal, control, _, _ = example
        record = decode(row)
        for group in ("all", lang, f"{lang}-{y}", family, f"{lang}-{family}",
                      f"class-{y}", f"{family}-{y}"):
            add(panels[group], y, focal, control, record)
        print(f"case={name} record={row}")
    print_rows("panel", panels)


def replay(outputs):
    targets = {}
    for name in ("corpora", "extra", "paired", "abstention", "evidence"):
        targets.update(manifest(name))
    groups = defaultdict(Counter)
    for file, pin in manifest("previous-passage").items():
        name = file.removesuffix(".proofs")
        # Only the historical #1297 column. No other arm is executed or consulted.
        old = checked(file, pin).splitlines()
        gold = checked(name + ".gold", targets[name + ".gold"]).splitlines()
        data = outputs[name]
        hans = name.startswith("hans-")
        for i, (prior, target, a, b) in enumerate(zip(old, gold, data[::2], data[1::2], strict=True)):
            y = int(target)
            if a > 2 or b > 2 or not 0 <= y <= (1 if hans else 2) or int(prior.split(b"\t", 1)[0]) != a:
                raise ValueError("drift in frozen #1297 or invalid class")
            if hans:
                a, b = min(a, 1), min(b, 1)
            ids = [name, "all"]
            if hans:
                ids.append("hans")
            if name.startswith("diag-"):
                ids.extend(["industry", name + "-" + ("en", "fr")[i // 3 % 2]])
            if not name.startswith(("study-", "outside-", "contrast-")):
                ids.append("legacy")
            for group in ids:
                paired(groups[group], y, a, b)
    if (groups["all"]["n"], groups["legacy"]["ref"], groups["all"]["ref"]) != (563380, 229896, 267187):
        raise ValueError("unexpected historical baseline")
    # HANS is binary. Its 'firm' counters have no three-way interpretation.
    for values in groups.values():
        for key in list(values):
            if key.endswith(("_firm", "_right")):
                del values[key]
    print_rows("history", groups)


if __name__ == "__main__":
    predictions = sealed()
    P["verify"]()
    review(predictions)
    replay(predictions)
    print("parity=exact reference=1297 weights=frozen qualified=0 promotion=none")
