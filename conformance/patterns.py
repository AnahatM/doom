#!/usr/bin/env python3
"""Random patterns of the `expect` subset (SPEC.md section 8) on random texts. An implementation must accept exactly what the
regular expressions of Python accept, which the reference uses.

    python3 conformance/patterns.py --doom ./target/release/doom [--seed N] [--rounds N]
"""
import argparse, os, random, re, shlex, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

LETTERS = "ab01_ .-é😀\n"
META = "\\.^$|()[]{}*+?-"
PER_PROGRAM = 60

def literal(r):
    c = r.choice(LETTERS + "[]().*")
    return "\\" + c if c in META else c

def bracket(r):
    items = [r.choice(["a-b", "0-1", "a-z", "0-9", "a", "_", " ", "\\-", "\\]", "\\\\", "\\^", ".", "é", "\n"])
             for _ in range(r.randint(1, 3))]
    dash = r.choice(["", "", "-"])
    return "[" + "".join(items) + dash + "]"

def item(r, depth, repeats):
    kind = r.random()
    if kind < .5: return literal(r)
    if kind < .8 or depth > 2: return bracket(r)
    return "(" + "|".join(sequence(r, depth + 1, repeats) for _ in range(r.randint(1, 3))) + ")"

def sequence(r, depth=0, repeats=2):
    # The engine of Python needs hours for deeply nested repeats, so what is repeated stays simple.
    out = ""
    for _ in range(r.randint(0, 3)):
        sign = r.choice(["", "", "", "+", "*", "?"]) if repeats else ""
        many = sign in ("+", "*")
        out += item(r, max(depth, 2) if many else depth, repeats - many) + sign
    return out

def pattern(r):
    branches = [r.choice(["", "", "^"]) + sequence(r) + r.choice(["", "", "$"]) for _ in range(r.choice([1, 1, 2]))]
    return "|".join(branches)

def text(r, p):
    if r.random() < .3: return "".join(r.choice(LETTERS) for _ in range(r.randint(0, 8)))
    # Mostly texts that follow the pattern, so that both answers are common.
    out = re.sub(r"\\(.)", r"\1", re.sub(r"\[\^?(\\?.)[^\]]*\]", r"\1", p, flags=re.S), flags=re.S)
    out = "".join(c for c in out if r.random() < .8 and c not in "^$|()*+?")
    return out[:10]

def quoted(p):
    for a, b in (("\\", "\\\\"), ('"', '\\"'), ("\n", "\\n"), ("{", "{{"), ("}", "}}")): p = p.replace(a, b)
    return f'"{p}"'

def run(doom, pairs):
    """Runs `expect` for each pair of pattern and text, and says at which one the program stopped."""
    lines = "".join(f'    print(expect(input("i{n}"), {quoted(p)}) == input("i{n}"))\n' for n, (p, _) in enumerate(pairs))
    with tempfile.TemporaryDirectory() as d:
        src, art = os.path.join(d, "p.doom"), os.path.join(d, "p.doomed")
        with open(src, "w", encoding="utf-8", newline="\n") as fh: fh.write("module p\nfn main() {\n" + lines + "}\n")
        b = subprocess.run(doom + ["build", src, "-o", art], capture_output=True, text=True, encoding="utf-8")
        if b.returncode: return "build: " + b.stderr[:300]
        given = [x for n, (_, t) in enumerate(pairs) for x in ("--input", f"i{n}={t}")]
        r = subprocess.run(doom + ["run", art] + given, capture_output=True, text=True, encoding="utf-8")
        done = r.stdout.count("true")
        if done == len(pairs) and r.returncode == 0: return None
        # The reference has no codes.
        failed = r.returncode == 3 and ("[R040]" in r.stderr or "DOOMED[" not in r.stderr)
        return done if failed else "run: " + r.stderr[:300]

def round_(doom, seed):
    r = random.Random(seed)
    yes, no = [], []
    while len(yes) < PER_PROGRAM or len(no) < 6:
        p = pattern(r); t = text(r, p)
        (yes if re.fullmatch(p, t) else no).append((p, t))
    wrong = []
    stopped = run(doom, yes[:PER_PROGRAM])
    if stopped is not None: wrong.append(("must match", yes[stopped] if isinstance(stopped, int) else stopped))
    for pair in no[:6]:
        if run(doom, [pair]) != 0: wrong.append(("must not match", pair))
    return wrong

def main():
    a = argparse.ArgumentParser()
    a.add_argument("--doom", required=True); a.add_argument("--seed", type=int, default=0)
    a.add_argument("--rounds", type=int, default=40)
    a = a.parse_args()
    doom = shlex.split(a.doom)
    doom[-1] = os.path.abspath(doom[-1])
    with ThreadPoolExecutor(8) as pool:
        wrong = [w for ws in pool.map(lambda n: round_(doom, a.seed + n), range(a.rounds)) for w in ws]
    for w in wrong[:10]: print("FAIL ", *map(ascii, w))
    print(f"{a.rounds * PER_PROGRAM} matching and {a.rounds * 6} other texts, {len(wrong)} differences")
    return 1 if wrong else 0

if __name__ == "__main__":
    sys.exit(main())
