#!/usr/bin/env python3
"""Every conformance suite, side by side. The exit code is 0 only if all of them passed.

    cargo build --release
    python3 conformance/all.py
"""
import argparse, os, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SUITES = ("types", "modules", "dependencies", "signing", "library", "flaws", "lines", "records", "secrets", "text", "library2", "time", "uploads", "outside", "contracts", "contracts2", "server", "files", "people", "people2", "joined", "deploy", "syntax", "jobs", "parallel", "data", "tools", "accounts", "forms", "connected", "live", "operations", "everyday", "noticed")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--doom", default=os.path.join(ROOT, "target", "release", "doom" + (".exe" if os.name == "nt" else "")))
    ap.add_argument("--at-once", type=int, default=max(2, (os.cpu_count() or 2) // 4), help="suites to run at the same time")
    a = ap.parse_args()
    doom = os.path.abspath(a.doom)
    if not os.path.exists(doom): sys.exit("build Doom first: cargo build --release")
    # run.py and interop.py split commands as a shell does, where a backslash would vanish.
    shown, python = doom.replace("\\", "/"), sys.executable.replace("\\", "/")
    script = lambda name, *args: [sys.executable, os.path.join(HERE, name), *args]
    cases = lambda *args: script("run.py", "--doom", f'"{shown}"', "--check-codes", "--jobs", "4", *args)
    work = {"cases": cases("--typed"), "strict": cases("--typed", "--cases", os.path.join(HERE, "strict.json"))}
    work |= {s: cases("--cases", os.path.join(HERE, s + ".json")) for s in SUITES}
    work["patterns"] = script("patterns.py", "--doom", f'"{shown}"')
    work["interop"] = script("interop.py", "--a", f'"{python}" "{ROOT.replace(chr(92), "/")}/reference/doom.py"', "--b", f'"{shown}"', "--typed-b")
    work["examples"] = [doom, "test", os.path.join(ROOT, "examples", "notes_test.doom")]
    start, failed = time.monotonic(), 0
    run = lambda command: subprocess.run(command, capture_output=True, encoding="utf-8", errors="replace", cwd=ROOT, env={**os.environ, "PYTHONIOENCODING": "utf-8"})
    with ThreadPoolExecutor(a.at_once) as pool:
        for name, done in zip(work, pool.map(run, work.values())):
            lines = done.stdout.strip().splitlines() or ["no output"]
            failed += done.returncode != 0
            print(f"{'FAIL' if done.returncode else 'ok':5}{name:14}{lines[-1]}", flush=True)
            for line in lines:
                if " repeated because this computer was late: " in line: print(f"{'':19}{line}", flush=True)
            if done.returncode: print("\n".join([l for l in lines if l.startswith("FAIL")] or [done.stderr[-2000:]]))
    print(f"\n{len(work) - failed} of {len(work)} suites passed in {time.monotonic() - start:.0f} s")
    return 1 if failed else 0

if __name__ == "__main__":
    sys.exit(main())
