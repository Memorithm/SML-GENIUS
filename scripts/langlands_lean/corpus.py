"""Reconstruct local gln source spans. No proof from another split is fetched."""
import json
from pathlib import Path
import re
import subprocess as sp
import sys
import unicodedata

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'langlands_minif2f'))
from extract import digest, inventory, require

GLN = "9924a353b78b2920c20fdf585ae0e302d6206451"
LICENSE = "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"
QUERY = r"^(private |protected )?(theorem|lemma) [A-Za-z0-9_]+ (\(|\{|:)?.*(Nat|Bool|Prop|ℕ|ℤ|Type|Sort|omega|decide)"
ALLOWED = set("ℕ ℤ ℝ ℚ Nat Int Real Bool Prop abs max min gcd succ pred add sub natAbs toNat true false id ite then if else Type True False".split())
BIND = r"(?:\(|\{|∀ |∃ )([a-zA-Z0-9αβγλεδζηθρμστφχψω_ ']+) :"
ORIGINAL = {"by omega", "by simp", "by nlinarith", "by norm_num", "by linarith",
            "by tauto", "by ring", "by grind", "by decide", "rfl",
            "Nat.lt_two_pow_self", "Nat.lt_two_pow_self.le", "(Nat.lt_pow_self l2).le",
            "Nat.not_dvd_of_pos_of_lt h0 h", "Nat.div_dvd_of_dvd hd",
            "(Nat.mul_max_mul_left ..).symm", "by rw [pow_succ, Nat.div_div_eq_div_mul]",
            "by rw [h, Int.toNat_natCast]", "h.trans (Nat.pow_le_pow_right two_pos h')"}


def normalize(s):
    s = re.sub(r"--[^\n]*", " ", s)
    names = list(dict.fromkeys(" ".join(re.findall(BIND, s)).split()))
    s = re.sub(r"[^\W\d][\w']*", lambda m: f"@{names.index(m[0])}@" if m[0] in names
               else m[0], s)
    return digest("".join(unicodedata.normalize("NFC", s).split()).encode())


def elementary(ty):
    if len(ty) > 310 or not re.fullmatch(
            r"[a-zA-Z0-9_'. :(){}αβγλεδζηθρμστφχψωℕℤℝℚ≤≥+∨∧↔¬≠∀∃→=<>!%∣/*^,\-]+", ty):
        return False
    if not re.search(r'[ℕℤℝℚ]|\b(Nat|Bool|Int|Real|Prop)\b', ty):
        return False
    if any(x in ty for x in ('--', '/-', '-/', '..', 'sorry', 'admit', 'axiom', 'by ', 'let ')):
        return False
    names = set(" ".join(re.findall(BIND, ty)).split())
    if any(len(x) > 10 for x in names):
        return False
    if not set(re.findall(r"[^\W\d][\w']*", ty)) <= names | ALLOWED:
        return False
    return max(map(int, re.findall('[0-9]+', ty)), default=0) <= 1000


def get_candidates(lines, excluded):
    seen = set()
    rows = []
    for line in lines:
        rev, path, number, src = line.rstrip().split(':', 3)
        require(rev == GLN, "unexpected revision")
        m = re.fullmatch(r'(?:(?:private|protected) )?(?:lemma|theorem) (\w+) (.+?) := (.+)', src)
        if not m or not elementary(m[2]):
            continue
        key = normalize(m[2])
        if key in seen or key in excluded:
            continue
        seen.add(key)
        rows.append(dict(revision=GLN, path=path, line=int(number), name=m[1],
                         statement=m[2], original=m[3] if m[3] in ORIGINAL else None,
                         source_sha256=digest(src.encode()), key=key))
    return sorted(rows, key=lambda x: (not x['original'], x['key']))


def main():
    gln, port, origin, out = map(Path, sys.argv[1:])
    cmd = ["git", "--no-replace-objects", "-C", str(gln)]
    lic = sp.check_output(cmd + ["show", GLN + ":LICENSE"])
    require(digest(lic) == LICENSE, "invalid gln license")
    require(sp.check_output(cmd + ["show", GLN + ":lean-toolchain"]).strip() ==
            b"leanprover/lean4:v4.34.1", "gln toolchain mismatch")
    panels, _, _ = inventory(port, origin)
    held = [{normalize(json.loads(line)['statement'].split(None, 2)[2])
             for line in panel.splitlines()} for panel in panels.values()]
    excluded = set.union(*held)
    with sp.Popen(cmd + ["grep", "-n", "-E", QUERY, GLN, "--", "*.lean"],
                  stdout=sp.PIPE, encoding="utf-8") as p:
        rows = get_candidates(p.stdout, excluded)
        require(p.wait() == 0, "source scan failed")
    out.mkdir(mode=0o700)
    (out / 'LICENSE').write_bytes(lic)
    (out / 'SOURCE').write_text(f"https://github.com/constantterm/gln/tree/{GLN}\n"
                                "Selected one-line headers. Declarations are renamed for replay.\n")
    raw = "".join(json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n" for r in rows).encode()
    (out / 'sources.jsonl').write_bytes(raw)
    print(json.dumps(dict(candidates=len(rows), source_pin=digest(raw),
                          normalized_mini_overlap=len(set.intersection(*held)),
                          gln_mini_overlap=len(excluded & {r['key'] for r in rows}))))


if __name__ == "__main__":
    main()
