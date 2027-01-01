#!/usr/bin/env python3
"""Measures what the paper says about speed, and keeps it in docs/measured.json, from where docs/numbers.py takes it.

    cargo build --release
    python docs/compare/measure.py             # about an hour. The computer may do other work: turns.py says why
    python docs/compare/measure.py --only labels

- "tasks": bench.py, whose table also goes to results-speed.txt
- "web": bench.py --web
- "builds": how long programs of several sizes take to build and to judge
- "labels": the tasks with a copy of Doom in which every label stays empty. It is made for this and thrown away.
"""
import argparse, json, os, platform, re, shutil, subprocess, sys, tempfile
from turns import in_turns, stay_on_fast_cores

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
EXE = ".exe" if os.name == "nt" else ""
DOOM = os.path.join(ROOT, "target", "release", "doom" + EXE)
KEPT = os.path.join(ROOT, "docs", "measured.json")

def ran(*command, **more):
    done = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace", **more)
    if done.returncode: sys.exit(f"{' '.join(command)}\n{done.stdout[-1500:]}{done.stderr[-1500:]}")
    return done.stdout

def bench(*options):
    """What bench.py says, and its numbers."""
    with tempfile.TemporaryDirectory() as work:
        kept = os.path.join(work, "found.json")
        out = ran(sys.executable, os.path.join(HERE, "bench.py"), *map(str, options), "--json", kept)
        with open(kept, encoding="utf-8") as f: return out, json.load(f)

def medians(found): return {name: said["median"] for name, said in found.items()}

def tasks(a):
    out, found = bench("--runs", a.runs, "--limit", a.limit)
    with open(os.path.join(HERE, "results-speed.txt"), "w", encoding="utf-8", newline="\n") as f: f.write(out)
    return {**{task: medians(all_) for task, all_ in found["tasks"].items()}, "all": found}

def web(a): return bench("--web", "--rounds", a.rounds)[1]

PART = """
struct R{i} {{ name: Str, age: Int }}

fn find{i}(name: Str) -> List[R{i}] {{
    return db.query[R{i}]("SELECT name, age FROM p WHERE name = {{name}}")
}}

fn show{i}(name: Str) {{
    for r in find{i}(name) {{
        let who = r.name
        if r.age > {i} {{ respond(html("<p>{{who}}</p>")) }}
    }}
}}
"""

def builds(a):
    with tempfile.TemporaryDirectory() as work:
        commands = {"start": [DOOM, "--version"]}
        for parts in (10, 100, 500, 1500):
            calls = "".join(f'    show{i}(input("n"))\n' for i in range(parts))
            text = "module g\nneeds db\n" + "".join(PART.format(i=i) for i in range(parts)) + f"\nfn main() {{\n{calls}}}\n"
            size, source = str(text.count("\n")), os.path.join(work, f"g{parts}.doom")
            with open(source, "w") as f: f.write(text)
            ran(DOOM, "build", source, "-o", source + "ed")
            # The file that is judged stays as it is.
            commands |= {f"build {size}": [DOOM, "build", source, "-o", source + ".again"], f"judge {size}": [DOOM, "judge", source + "ed"]}
        stay_on_fast_cores()
        found, how = in_turns(commands, a.runs, a.limit)
    sizes = [name.split()[1] for name in commands if name.startswith("build")]
    return {**{n: [found[f"build {n}"]["median"], found[f"judge {n}"]["median"]] for n in sizes}, "start": found["start"]["median"], "all": {"found": found, "how": how}}

def labels(a):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        copy, plain = os.path.join(work, "doom"), os.path.join(work, "target", "release", "doom" + EXE)
        shutil.copytree(ROOT, copy, ignore=shutil.ignore_patterns("target", ".git", "out", "node_modules", "pdf"))
        path = os.path.join(copy, "crates", "doom-vm", "src", "value.rs")
        with open(path, encoding="utf-8") as f: text = f.read()
        # Every label begins with one of these constants. If all are empty, so is whatever is made of them.
        text, count = re.subn(r"= Label\(label::[^)]*\);", "= Label(0);", text)
        if count < 10: sys.exit("the labels are made in another way now. Correct docs/compare/measure.py")
        with open(path, "w", encoding="utf-8") as f: f.write(text)
        ran("cargo", "build", "--release", "-p", "doom-cli", "--target-dir", os.path.join(work, "target"), cwd=copy)
        commands = {}
        for task in ("fib", "collatz", "page", "data"):
            made = os.path.join(work, task + ".doomed")
            ran(DOOM, "build", os.path.join(HERE, "speed", task + ".doom"), "-o", made)
            commands |= {(task, doom): [doom, "run", made, "--fuel", "5000000000"] for doom in (DOOM, plain)}
        stay_on_fast_cores()
        found, how = in_turns(commands, a.runs, a.limit)
    said = lambda what: {task: [found[task, doom][what] for doom in (DOOM, plain)] for task in dict.fromkeys(t for t, _ in commands)}
    return {**said("median"), "all": {what: said(what) for what in ("least", "spread")} | {"how": how}}

PARTS = {"tasks": tasks, "web": web, "builds": builds, "labels": labels}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", choices=PARTS)
    ap.add_argument("--runs", type=int, default=21, help="rounds that count [default: 21]")
    ap.add_argument("--rounds", type=int, default=15, help="rounds for the web servers [default: 15]")
    ap.add_argument("--limit", type=int, default=50, help="how busy other programs may keep the processors in a round that counts, in %% [default: 50]")
    a = ap.parse_args()
    kept = json.load(open(KEPT, encoding="utf-8")) if os.path.exists(KEPT) else {}
    version = ran(DOOM, "--version").split()[1]
    for name in [a.only] if a.only else PARTS:
        kept[name] = {"version": version, "computer": f"{platform.system()} {platform.machine()}, {os.cpu_count()} threads", "rounds": a.rounds if name == "web" else a.runs, **PARTS[name](a)}
        print(name, json.dumps(kept[name]), flush=True)
        with open(KEPT, "w", encoding="utf-8", newline="\n") as f: json.dump(kept, f, indent=1); f.write("\n")
    print("now run: python docs/numbers.py")

if __name__ == "__main__":
    main()
