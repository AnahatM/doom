#!/usr/bin/env python3
"""Compares the Rust libraries that Doom is made of with the public list of known flaws in them.

    git clone --depth 1 https://github.com/rustsec/advisory-db
    python3 conformance/libraries.py --list advisory-db

The list is the RustSec advisory database, as a folder or as the .zip that GitHub offers. This script reads it
and Cargo.lock on this computer and sends nothing. The exit code is 1 if a library has a known flaw, and 2 if
something could not be read, because an entry that nobody understood is no good news.

Entries that only inform, for example that nobody looks after a library any more, are shown and do not fail,
except those about code that can break memory safety ("unsound").
"""
import argparse, os, re, sys, zipfile

try: import tomllib
except ImportError: sys.exit("Python 3.11 or later is needed to read TOML")

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENTRY = re.compile(r"(?:^|/)crates/[^/]+/RUSTSEC-\d+-\d+\.md$")
FENCE = re.compile(r"^```toml\r?\n(.*?)^```", re.S | re.M)
VERSION = re.compile(r"(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$")
LAST = (1, ())

class Unclear(Exception): pass

def parts(text):
    """The numbers that are given, and what stands after `-`. A version without that is the later one."""
    m = VERSION.match(text.strip())
    if not m: raise Unclear(f"version {text!r}")
    before = LAST
    if m[4]: before = (0, tuple((0, int(p), "") if p.isdigit() else (1, 0, p) for p in m[4].split(".")))
    return [int(n) for n in m.groups()[:3] if n is not None], before

def full(text):
    numbers, before = parts(text)
    return tuple(numbers + [0] * (3 - len(numbers))), before

def above(numbers, at):
    """The first version after all those that share the numbers up to `at`."""
    return tuple(numbers[:at] + [numbers[at] + 1] + [0] * (2 - at)), (0, ())

def meets(version, rule):
    """Whether a version meets a rule of Cargo such as `>= 1.2.3, < 2`."""
    for one in rule.split(","):
        op, text = re.match(r"\s*(>=|<=|>|<|=|\^|~)?\s*(.*)$", one, re.S).groups()
        if text.strip() == "*" and not op: continue
        numbers, _ = parts(text)
        low, last = full(text), len(numbers) - 1
        if op == ">=": ok = version >= low
        elif op == "<": ok = version < low
        elif op == ">": ok = version > low if last == 2 else version >= above(numbers, last)
        elif op == "<=": ok = version <= low if last == 2 else version < above(numbers, last)
        elif op == "=": ok = version == low if last == 2 else low <= version < above(numbers, last)
        elif op == "~": ok = low <= version < above(numbers, min(last, 1))
        else:
            first = next((i for i, n in enumerate(numbers) if n), last)
            ok = low <= version < above(numbers, first)
        if not ok: return False
    return True

def entries(path):
    if os.path.isdir(path):
        for at, _, names in os.walk(path):
            for name in names:
                file = os.path.join(at, name).replace(os.sep, "/")
                if ENTRY.search(file): yield file, open(file, encoding="utf-8").read()
    else:
        with zipfile.ZipFile(path) as z:
            for name in z.namelist():
                if ENTRY.search(name): yield name, z.read(name).decode("utf-8")

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--list", required=True, help="the RustSec advisory database, a folder or a .zip")
    ap.add_argument("--lock", default=os.path.join(ROOT, "Cargo.lock"))
    a = ap.parse_args()
    ours = {}
    with open(a.lock, "rb") as f:
        for p in tomllib.load(f)["package"]:
            if "source" in p: ours.setdefault(p["name"], []).append(p["version"])
    read, flaws, news, unclear = 0, [], [], []
    for file, text in entries(a.list):
        read += 1
        name = file.split("/")[-1]
        try:
            entry = tomllib.loads(FENCE.search(text)[1])
            about, versions = entry["advisory"], entry["versions"]
            if about["package"] not in ours or "withdrawn" in about: continue
            safe = versions["patched"] + versions.get("unaffected", [])
            title = re.search(r"^# (.+)$", text[FENCE.search(text).end():], re.M)
            for v in ours[about["package"]]:
                if any(meets(full(v), rule) for rule in safe): continue
                kind = about.get("informational")
                line = f"{about['id']}  {about['package']} {v}  {title[1].strip() if title else ''}"
                if versions["patched"]: line += f"  (solved in {' or '.join(versions['patched'])})"
                (news if kind and kind != "unsound" else flaws).append(line + (f"  [{kind}]" if kind else ""))
        except (Unclear, KeyError, TypeError, AttributeError, ValueError) as e:
            unclear.append(f"{name}: {type(e).__name__} {e}")
    for title, lines in [("known flaw", flaws), ("for information", news), ("not understood", unclear)]:
        for line in sorted(lines): print(f"{title}: {line.encode('ascii', 'backslashreplace').decode()}")
    print(f"{sum(map(len, ours.values()))} libraries compared with {read} entries: {len(flaws)} known flaws")
    if not read: print("no entries were found: is this the RustSec advisory database?")
    sys.exit(2 if unclear or not read else 1 if flaws else 0)

if __name__ == "__main__":
    main()
