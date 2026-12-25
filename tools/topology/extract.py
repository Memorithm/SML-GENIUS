"""Lecture statique d'une copie du dépôt SML-GENIUS.

Produit un dictionnaire « brut » : crates, modules de bibliothèque et leurs
`use`, cibles cargo (bins, exemples, tests, benchs), workflows et scripts qui
les lancent, filtres `cargo test`, drapeaux de ligne de commande et noms de
fonctions. Aucune dépendance hors bibliothèque standard ; seul `cargo metadata`
est appelé (hors ligne, sans résolution des dépendances).
"""

import collections
import json
import os
import re
import subprocess

TEXT_SUFFIXES = (".rs", ".yml", ".yaml", ".sh", ".py", ".toml", ".md")


def rd(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as handle:
            return handle.read()
    except OSError:
        return ""


def strip_tests(text):
    """Retire le bloc `#[cfg(test)] mod x {` et tout ce qui suit (heuristique
    usuelle du dépôt : le module de tests est en fin de fichier)."""
    match = re.search(r"^\s*#\[cfg\(test\)\]\s*\n\s*(pub\s+)?mod\s+\w+\s*\{", text, re.M)
    return text[: match.start()] if match else text


def strip_comments(text):
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return re.sub(r"(?<![:\"])//[^\n]*", "", text)


def loc(text):
    return sum(1 for line in text.splitlines() if line.strip())


def refs(text, prefix):
    """Noms atteints par `prefix::nom` ou `prefix::{a, b::{..}, c}` (arbres
    imbriqués). Renvoie un Counter nom -> occurrences."""
    out = collections.Counter()
    for match in re.finditer(prefix + r"\s*::\s*(\w+)", text):
        out[match.group(1)] += 1
    for match in re.finditer(prefix + r"\s*::\s*\{", text):
        i, depth, cur, parts = match.end(), 1, "", []
        while i < len(text) and depth > 0:
            ch = text[i]
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    break
            if depth == 1 and ch == ",":
                parts.append(cur)
                cur = ""
            else:
                cur += ch
            i += 1
        parts.append(cur)
        for part in parts:
            head = re.match(r"\s*(\w+)", part)
            if head:
                out[head.group(1)] += 1
    return out


def rs_files(directory):
    found = []
    for base, _, files in os.walk(directory):
        found += [os.path.join(base, f) for f in files if f.endswith(".rs")]
    return sorted(found)


def pub_items(text):
    """Éléments publics de premier niveau (fonctions, types, traits)."""
    items = re.findall(r"^pub\s+(?:const\s+|async\s+|unsafe\s+)*(fn|struct|enum|trait|type)\s+(\w+)", text, re.M)
    return [f"{kind} {name}" for kind, name in items]


def cargo_metadata(root):
    raw = subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline"],
        cwd=root,
        stderr=subprocess.DEVNULL,
    )
    return json.loads(raw)


def _target_files(src_path):
    """Fichiers d'une cible : `main.rs` et son dossier, ou `nom.rs` et le
    dossier frère `nom/` (modules du binaire)."""
    files = [src_path]
    base = os.path.dirname(src_path)
    if os.path.basename(src_path) == "main.rs":
        files = rs_files(base)
    else:
        sibling = src_path[:-3]
        if os.path.isdir(sibling):
            files = [src_path] + rs_files(sibling)
    return files


def launched(text, launch_re, target_names, any_dir=False):
    """Cibles lancées par un texte : `--bin x`, `--example x`, `--test x`,
    ou un chemin `release/x` (`/x` pour les scripts)."""
    flag_re, dir_re, slash_re = launch_re
    hits = set()
    for m in flag_re.finditer(text):
        kind = m.group(1)[2:]
        if m.group(2) in target_names[kind]:
            hits.add(f"{kind}:{m.group(2)}")
    for m in (slash_re if any_dir else dir_re).finditer(text):
        if m.group(1) in target_names["bin"]:
            hits.add(f"bin:{m.group(1)}")
    return hits


def cargo_commands(text):
    """Commandes cargo logiques (lignes jointes sur `\\`) qui visent ce
    dépôt : on écarte `--manifest-path` et les paquets hors `sml-*`."""
    out, buf, start = [], "", 0
    for line_no, line in enumerate(text.splitlines(), 1):
        if not buf:
            start = line_no
        stripped = line.rstrip()
        if stripped.endswith("\\"):
            buf += stripped[:-1] + " "
            continue
        cmd = buf + stripped
        buf = ""
        if not re.search(r"\bcargo\b", cmd) or "--manifest-path" in cmd:
            continue
        packages = re.findall(r"(?:-p|--package)[ =]+([\w-]+)", cmd)
        if any(not p.startswith("sml") for p in packages):
            continue
        out.append((start, cmd))
    return out


FLAG_RE = re.compile(r"\"(--[a-z][a-z0-9-]{2,})\"")


def extract(root, metadata=None):
    root = os.path.abspath(root)
    meta = metadata or cargo_metadata(root)
    rel = lambda p: os.path.relpath(p, root)  # noqa: E731
    crates, targets = {}, []
    lib_dirs = {}
    for pkg in meta["packages"]:
        cdir = os.path.dirname(pkg["manifest_path"])
        if not os.path.abspath(cdir).startswith(root):
            continue
        name = pkg["name"]
        ident = name.replace("-", "_")
        normal = [d["name"] for d in pkg["dependencies"] if d.get("kind") is None]
        deps = sorted({d for d in normal if d.startswith("sml")})
        dev = sorted({d["name"] for d in pkg["dependencies"] if d["name"].startswith("sml") and d.get("kind") == "dev"})
        ext = sorted({d for d in normal if not d.startswith("sml")})
        lib = [t for t in pkg["targets"] if "lib" in t["kind"] or "rlib" in t["kind"]]
        mods = {}
        lib_text = ""
        if lib:
            lib_path = lib[0]["src_path"]
            src_dir = os.path.dirname(lib_path)
            lib_dirs[name] = src_dir
            lib_text = rd(lib_path)
            for match in re.finditer(
                r"^\s*(?:#\[[^\]]*\]\s*)*(pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;", lib_text, re.M
            ):
                mod = match.group(2)
                files = []
                single = os.path.join(src_dir, mod + ".rs")
                folder = os.path.join(src_dir, mod)
                if os.path.exists(single):
                    files.append(single)
                if os.path.isdir(folder):
                    files += rs_files(folder)
                raw_text = "".join(rd(f) for f in files)
                body = strip_comments("".join(strip_tests(rd(f)) for f in files))
                uses = refs(body, r"crate")
                if len(files) == 1:
                    uses.update(refs(body, r"(?<!\w)super"))
                main_file = files[0] if files else lib_path
                mods[mod] = {
                    "files": len(files),
                    "loc": loc(raw_text),
                    "pub": bool(match.group(1)),
                    "uses": dict(uses),
                    "path": rel(main_file),
                    "line": lib_text[: match.start()].count("\n") + 1,
                    "reexported": bool(re.search(r"pub\s+use\s+(?:self::)?" + mod + r"::", lib_text)),
                    "items": pub_items(strip_tests(rd(main_file)))[:40],
                    "all_files": [rel(f) for f in files],
                }
            names = set(mods)
            for mod in mods.values():
                mod["uses"] = {u: n for u, n in mod["uses"].items() if u in names}
            for mod_name, mod in mods.items():
                mod["uses"].pop(mod_name, None)
        # Une dépendance normale utilisée seulement par tests/ ou examples/
        # devrait être une dev-dependency : on ne lit que src/.
        crate_text = "".join(strip_comments(rd(f)) for f in rs_files(os.path.join(cdir, "src")))
        all_text = "".join(strip_comments(rd(f)) for f in rs_files(cdir))
        crates[name] = {
            "ident": ident,
            "deps": deps,
            "dev_deps": dev,
            "ext": ext,
            "mods": mods,
            "dir": rel(cdir),
            "lib": rel(lib[0]["src_path"]) if lib else None,
            "manifest": rel(pkg["manifest_path"]),
            "deps_used": sorted(d for d in deps if re.search(r"(?<!\w)" + d.replace("-", "_") + r"\b", crate_text)),
            "deps_any": sorted(d for d in deps if re.search(r"(?<!\w)" + d.replace("-", "_") + r"\b", all_text)),
        }
        for tgt in pkg["targets"]:
            kind = tgt["kind"][0]
            if kind in ("lib", "rlib", "proc-macro", "custom-build"):
                continue
            files = _target_files(tgt["src_path"])
            text = "".join(rd(f) for f in files)
            targets.append(
                {
                    "crate": name,
                    "kind": kind,
                    "name": tgt["name"],
                    "path": rel(tgt["src_path"]),
                    "files": [rel(f) for f in files],
                    "loc": loc(text),
                    "flags": sorted(set(FLAG_RE.findall(text))) if kind == "bin" else [],
                    "_text": strip_comments(text),
                }
            )

    idents = {c["ident"]: n for n, c in crates.items()}
    for tgt in targets:
        uses = {}
        for ident, crate in idents.items():
            hit = set(refs(tgt["_text"], r"(?<!\w)" + ident)) & set(crates[crate]["mods"])
            if hit:
                uses[crate] = sorted(hit)
        tgt["uses"] = uses

    # Usages entre crates depuis les modules de bibliothèque.
    for name, crate in crates.items():
        if name not in lib_dirs:
            continue
        for mod_name, mod in crate["mods"].items():
            text = strip_comments("".join(strip_tests(rd(os.path.join(root, f))) for f in mod["all_files"]))
            for ident, other in idents.items():
                if other == name:
                    continue
                hit = refs(text, r"(?<!\w)" + ident)
                hit = {u: n for u, n in hit.items() if u in crates[other]["mods"]}
                if hit:
                    mod.setdefault("xuses", {})[other] = hit

    # Noms de tests par crate (pour vérifier les filtres `cargo test`).
    test_names = {}
    for name, crate in crates.items():
        cands = set()
        cdir = os.path.join(root, crate["dir"])
        for path in rs_files(cdir):
            relp = os.path.relpath(path, cdir)
            parts = relp[:-3].split(os.sep)
            if parts and parts[0] in ("src", "tests", "examples", "benches"):
                parts = parts[1:]
            parts = [p for p in parts if p not in ("lib", "main", "mod")]
            modpath = "::".join(parts)
            text = rd(path)
            for fn in re.findall(r"\bfn\s+(\w+)", text):
                cands.add(fn)
                if modpath:
                    cands.add(f"{modpath}::{fn}")
                    cands.add(f"{modpath}::tests::{fn}")
            for sub in re.findall(r"\bmod\s+(\w+)", text):
                cands.add(f"{modpath}::{sub}" if modpath else sub)
            if modpath:
                cands.add(modpath)
        test_names[name] = sorted(cands)

    # Workflows : cibles lancées, paquets, filtres de tests, références cassées.
    workflows = {}
    wdir = os.path.join(root, ".github", "workflows")
    target_names = collections.defaultdict(set)
    for tgt in targets:
        target_names[tgt["kind"]].add(tgt["name"])
    all_names = "|".join(sorted({re.escape(t["name"]) for t in targets}, key=len, reverse=True))
    launch_re = (
        re.compile(r"(--bin|--example|--test|--bench)[ =]+(" + all_names + r")(?![\w-])"),
        re.compile(r"(?:release|debug)/(" + all_names + r")(?![\w-])"),
        re.compile(r"/(" + all_names + r")(?![\w-])"),
    )
    for fname in sorted(os.listdir(wdir)) if os.path.isdir(wdir) else []:
        text = rd(os.path.join(wdir, fname))
        hits, broken = launched(text, launch_re, target_names), set()
        commands = cargo_commands(text)
        cargo_lines = "\n".join(cmd for _, cmd in commands)
        for flag, kind in (("--bin", "bin"), ("--example", "example"), ("--test", "test")):
            for ref in re.findall(re.escape(flag) + r"[ =]+([A-Za-z][\w-]*)", cargo_lines):
                if ref not in target_names[kind]:
                    broken.add(f"{kind}:{ref}")
        packages = set(re.findall(r"(?:-p|--package)[ =]+(sml-[\w-]+)", text))
        for pkg in packages - set(crates):
            broken.add(f"package:{pkg}")
        filters = []
        for line_no, line in commands:
            if not re.search(r"cargo (?:\+\S+ )?(?:test|nextest run)\b", line):
                continue
            toks = line.split()
            pkg = filt = None
            started = skip = False
            for i, tok in enumerate(toks):
                if tok in ("test", "run") and not started:
                    started = True
                    continue
                if not started:
                    continue
                if tok == "--":
                    break
                if skip:
                    skip = False
                    continue
                if tok in ("-p", "--package"):
                    pkg = toks[i + 1] if i + 1 < len(toks) else None
                    skip = True
                    continue
                if tok in ("--features", "--test", "--example", "--bin", "-j", "--target", "--profile", "-F", "--target-dir", "--manifest-path"):
                    skip = True
                    continue
                if tok.startswith("-") or tok.startswith("$") or tok.startswith('"'):
                    continue
                if re.match(r"^[a-z_][\w:]*$", tok):
                    filt = tok
                    break
            if pkg and filt:
                filters.append({"package": pkg, "filter": filt, "line": line_no})
            elif not filt and (pkg or re.search(r"--(?:workspace|all)\b", line)) and "--doc" not in line:
                filters.append({"package": pkg or "*", "filter": None, "line": line_no})
        research = sorted(set(re.findall(r"research/[A-Za-z0-9_/.-]+\.rs", text)))
        workflows[fname] = {
            "targets": sorted(hits),
            "packages": sorted(packages),
            "calls": sorted(set(re.findall(r"uses:\s*\./\.github/workflows/([\w.-]+)", text))),
            "dispatch": "workflow_dispatch" in text,
            "pr": bool(re.search(r"^\s*pull_request", text, re.M)),
            "push": bool(re.search(r"^\s*push\s*:", text, re.M)),
            "schedule": bool(re.search(r"^\s*schedule\s*:", text, re.M)),
            "selfhosted": "self-hosted" in text,
            "broken": sorted(broken),
            "filters": filters,
            "research": research,
            "scripts": sorted(set(re.findall(r"\b(scripts/[\w./-]+\.(?:sh|py))", text))),
        }

    scripts = {}
    if os.path.isdir(os.path.join(root, "scripts")):
        for base, _, files in os.walk(os.path.join(root, "scripts")):
            for fname in files:
                path = os.path.join(base, fname)
                if not fname.endswith((".sh", ".py", ".rs")):
                    continue
                text = rd(path)
                hits = {h for h in launched(text, launch_re, target_names, any_dir=True) if not h.startswith(("test:", "bench:"))}
                if hits:
                    scripts[rel(path)] = sorted(hits)

    research_files = sorted(rel(p) for p in rs_files(os.path.join(root, "research")))
    docs = []
    ddir = os.path.join(root, "docs")
    for base, _, files in os.walk(ddir):
        for fname in files:
            if fname.endswith(".md"):
                path = os.path.join(base, fname)
                text = rd(path)
                title = re.search(r"^#\s+(.+)$", text, re.M)
                cited = sorted(set(re.findall(r"(?<![\w/.-])((?:crates|scripts|research|tools)/[A-Za-z0-9_./-]+\.(?:rs|sh|py|toml))\b", text)))
                docs.append({"path": rel(path), "title": title.group(1).strip() if title else fname, "cited": cited})
    docs.sort(key=lambda d: d["path"])

    for tgt in targets:
        del tgt["_text"]
    return {
        "crates": crates,
        "targets": targets,
        "workflows": workflows,
        "scripts": scripts,
        "test_names": test_names,
        "research_files": research_files,
        "docs": docs,
    }


def scan_external(repos, targets):
    """Cherche dans d'autres dépôts (RemoteOps, scirust…) les lancements des
    bins et exemples SML. `repos` : {nom: chemin}."""
    hits = collections.defaultdict(set)
    commits = {}
    kinds = collections.defaultdict(set)
    for t in targets:
        if t["kind"] in ("bin", "example"):
            kinds[t["name"]].add(t["kind"])
    names = "|".join(sorted((re.escape(n) for n in kinds), key=len, reverse=True))
    pat = re.compile(r"(--bin|--example)[ =]+(" + names + r")(?![\w-])|(?:release|debug)/(" + names + r")(?![\w-])")
    for name, path in repos.items():
        try:
            commits[name] = subprocess.check_output(["git", "rev-parse", "--short", "HEAD"], cwd=path, text=True).strip()
        except (OSError, subprocess.CalledProcessError):
            commits[name] = None
        for sub in (".github/workflows", "ops", "sml", "scripts"):
            for base, _, files in os.walk(os.path.join(path, sub)):
                for fname in files:
                    if not fname.endswith(TEXT_SUFFIXES):
                        continue
                    fpath = os.path.join(base, fname)
                    if os.path.getsize(fpath) > 2_000_000:
                        continue
                    text = rd(fpath)
                    if "sml" not in text:
                        continue
                    where = f"{name}/{os.path.relpath(fpath, path)}"
                    for m in pat.finditer(text):
                        if m.group(2):
                            kind = "bin" if m.group(1) == "--bin" else "example"
                            if kind in kinds[m.group(2)]:
                                hits[f"{kind}:{m.group(2)}"].add(where)
                        elif "bin" in kinds[m.group(3)]:
                            hits[f"bin:{m.group(3)}"].add(where)
    return {"repos": commits, "hits": {k: sorted(v) for k, v in sorted(hits.items())}}
