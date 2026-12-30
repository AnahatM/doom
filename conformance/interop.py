#!/usr/bin/env python3
"""Checks that artifacts built by one Doom implementation judge and run on another, both ways.

    python3 conformance/interop.py --a "python3 reference/doom.py" --b ./target/release/doom

Uses every accepted case of cases.json. Each artifact is signed by its builder, judged by the other
side with --require-signature, and run there; exit code and output must match the case. With
--typed-b, B builds the annotated sources of typed.json, and cases it refuses are left out for it.
"""
import argparse, json, os, shlex, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from run import load_cases

HERE = os.path.dirname(os.path.abspath(__file__))

def command(text):
    cmd = shlex.split(text)
    if os.path.exists(cmd[-1]): cmd[-1] = os.path.abspath(cmd[-1])
    return cmd

def check(job):
    c, builder, runner = job
    with tempfile.TemporaryDirectory() as d:
        shutil.copytree(os.path.join(HERE, "fixture", "data"), os.path.join(d, "data"))
        src, art = os.path.join(d, "case.doom"), os.path.join(d, "case.doomed")
        with open(src, "w", encoding="utf-8") as fh: fh.write(c["source"])
        env = {k: v for k, v in os.environ.items() if not k.startswith("DOOM_")}
        env["DOOM_BUILD_KEY"] = "interop"
        env.update({"DOOM_SECRET_" + k: v for k, v in c["secrets"].items()})
        def call(cmd, *args):
            return subprocess.run(cmd + list(args), capture_output=True, text=True, env=env, cwd=d, timeout=120)
        b = call(builder, "build", src, "-o", art)
        if b.returncode: return f"build exit {b.returncode}: {b.stderr.strip()[:200]}"
        j = call(runner, "judge", art, "--require-signature")
        if j.returncode: return f"judge exit {j.returncode}: {j.stderr.strip()[:200]}"
        inputs = [x for k, v in c["inputs"].items() for x in ("--input", f"{k}={v}")]
        r = call(runner, "run", art, "--root", d, *inputs)
        want = (c["expect"]["exit"], c["expect"]["stdout"])
        if (r.returncode, r.stdout) != want: return f"got {(r.returncode, r.stdout)}, expected {want}"

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--a", required=True, help="command of one implementation")
    ap.add_argument("--b", required=True, help="command of the other")
    ap.add_argument("--typed-b", action="store_true", help="B has static types")
    a = ap.parse_args()
    def built(typed):
        cases = load_cases(os.path.join(HERE, "cases.json"), typed)
        return [c for c in cases if c["expect"].get("build") != "refused"]
    ca, cb = command(a.a), command(a.b)
    failed = 0
    with ThreadPoolExecutor(4) as pool:
        for name, cases, builder, runner in (("a builds, b runs", built(False), ca, cb),
                                             ("b builds, a runs", built(a.typed_b), cb, ca)):
            results = list(pool.map(check, [(c, builder, runner) for c in cases]))
            for c, why in zip(cases, results):
                if why: print(f"FAIL  [{name}] {c['name']}  -- {why}")
            bad = sum(bool(w) for w in results); failed += bad
            print(f"{name}: {len(cases) - bad}/{len(cases)} passed")
    return 1 if failed else 0

if __name__ == "__main__":
    sys.exit(main())
