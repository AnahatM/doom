#!/usr/bin/env python3
"""Attacks Doom with random programs (SPEC.md section 16).

    python3 conformance/fuzz.py --hours 24

First it builds every program of the conformance suites and the examples. Then it runs four attacks:

- "artifacts" changes these programs after they were compiled, seals them again as an attacker could, and
  gives them to the judge. What the judge accepts runs and answers random requests.
- "sources" changes the source code and takes it all the way through formatter, compiler, judge and runtime.
- "reference" makes random programs of Part A, which the Python reference compiles and runs, and compares
  what the Rust runtime does with the same artifacts.
- "secrets" runs a program twice, with other secrets and everything else the same, and compares all that can
  be seen from outside (SPEC.md section 6.7). It takes the programs above that hold a secret and random ones
  from secret_programs.py, as they are and changed after they were compiled.

All but the random programs are written in Rust, in crates/doom-vm/src/fuzz.rs and crates/doom-cli/tests/fuzz.rs, and say
there what must never happen. Whatever breaks a rule is kept in the folder that is shown at the end. --hours
counts the time of all processor cores together. No program that is tried can start another program or use
the network, and files are in a temporary folder. If something failed, that folder stays, "failures/why.txt" in it says all
that is known about it, and the exit code is 1.
"""
import secret_programs
import argparse, glob, json, os, random, re, shutil, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

def processor_seconds(process):
    """What the finished process used on all cores."""
    if os.name != "nt":
        # The system only knows the sum of all that have ended, so each call says what was added since the last one.
        import resource
        used, before = resource.getrusage(resource.RUSAGE_CHILDREN), processor_seconds.before
        processor_seconds.before = used.ru_utime + used.ru_stime
        return processor_seconds.before - before
    import ctypes
    times = [ctypes.c_ulonglong() for _ in range(4)]
    ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(int(process._handle)), *map(ctypes.byref, times))
    return (times[2].value + times[3].value) / 1e7

processor_seconds.before = 0.0

# Other work on this computer goes first.
QUIET = {"creationflags": subprocess.BELOW_NORMAL_PRIORITY_CLASS} if os.name == "nt" else {"preexec_fn": lambda: os.nice(10)}

def asked(raw):
    """A request of a case. What a visit kept from an earlier answer is mostly the session, or a code in a form."""
    head, end, body = raw.partition("\r\n\r\n")
    if "$LENGTH" in head:
        body = re.sub(r"\$[A-Z0-9_]+", "123456", body)
        head = head.replace("$LENGTH", str(len(body.encode("utf-8", "replace"))))
    return re.sub(r"\$(?!PORT)[A-Z_]+", "$SESSION", head + end + body)

def programs():
    """Every case and example: its files, the name of the entry, its requests and its replies."""
    for path in sorted(glob.glob(os.path.join(HERE, "*.json"))):
        cases = json.load(open(path, encoding="utf-8")).get("cases")
        for c in cases if isinstance(cases, list) else []:
            files = {k: v for k, v in c.get("files", {}).items() if k.endswith(".doom")}
            entry = "main.doom" if "main.doom" in files else "app.doom"
            if "source" in c: files[entry] = c["source"]
            if entry not in files: continue
            files = {k: v.replace("$PORT", "8080").replace("$MAIL", "9925") for k, v in files.items()}
            yield files, entry, [asked(v["send"]) for v in c.get("visits", []) if "send" in v], c.get("serve", [])
    for path in glob.glob(os.path.join(ROOT, "examples", "*.doom")):
        yield {"app.doom": open(path, encoding="utf-8").read()}, "app.doom", [], []

def build(doom, folder, n, program):
    files, entry, requests, replies = program
    place = os.path.join(folder, "build", str(n))
    os.makedirs(place)
    for name, text in files.items():
        with open(os.path.join(place, os.path.basename(name)), "w", encoding="utf-8", newline="") as f: f.write(text)
    done = subprocess.run([doom, "build", entry, "-o", "out.doomed"], cwd=place, capture_output=True)
    if done.returncode: return None
    body = json.load(open(os.path.join(place, "out.doomed"), encoding="utf-8"))["body"]
    clean = lambda texts: [t.encode("utf-8", "replace").decode("utf-8") for t in texts]
    return json.dumps({"body": body, "requests": clean(requests), "replies": clean(replies)})

def prepare(doom, folder, seed):
    os.makedirs(os.path.join(folder, "failures"))
    found = list(programs())
    with ThreadPoolExecutor(12) as pool: lines = [l for l in pool.map(lambda j: build(doom, folder, *j), enumerate(found)) if l]
    with open(os.path.join(folder, "programs.jsonl"), "w", encoding="utf-8") as f: f.write("\n".join(lines))
    sources = [[files[entry], *(text for name, text in sorted(files.items()) if name != entry)] for files, entry, *_ in found]
    with open(os.path.join(folder, "sources.json"), "w", encoding="utf-8", errors="replace") as f: json.dump(sources, f)
    # Programs that hold secrets, for the attack of this name.
    made = [({"app.doom": secret_programs.program(random.Random(f"{seed}-{n}"))}, "app.doom", [], []) for n in range(3000)]
    with ThreadPoolExecutor(12) as pool: more = [l for l in pool.map(lambda j: build(doom, folder, len(found) + j[0], j[1]), enumerate(made)) if l]
    os.makedirs(os.path.join(folder, "secrets", "failures"))
    with open(os.path.join(folder, "secrets", "programs.jsonl"), "w", encoding="utf-8") as f: f.write("\n".join(lines + more))
    shutil.rmtree(os.path.join(folder, "build"))
    return len(lines), len(sources), len(more)

def tests(target):
    """The programs with the Rust tests, built with optimisation: package -> file."""
    done = subprocess.run(["cargo", "test", "--release", "--no-run", "--offline", "--target-dir", target, "-p", "doom-vm", "-p", "doom-cli",
        "--message-format", "json"], cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8", check=True)
    made = [json.loads(l) for l in done.stdout.splitlines() if '"executable":"' in l]
    return {m["target"]["name"]: m["executable"] for m in made if m["profile"]["test"]}

def attack(program, test, folder, seconds, threads, seed, failures):
    """Runs one process for each thread. Returns what they counted, what is wrong, and their processor time. All that is
    known about a failure goes into the folder `failures`."""
    def start(part):
        env = {**os.environ, "DOOM_FUZZ_DIR": folder, "DOOM_FUZZ_SECONDS": str(int(seconds)), "DOOM_FUZZ_PART": str(part), "DOOM_FUZZ_SEED": str(seed)}
        return subprocess.Popen([program, test, "--exact", "--ignored", "--nocapture"], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8", errors="replace", **QUIET)
    processes = [start(part) for part in range(threads)]
    with ThreadPoolExecutor(threads) as pool: outs = list(pool.map(lambda p: p.communicate()[0], processes))
    total, bad = {}, []
    for part, (process, out) in enumerate(zip(processes, outs)):
        lines = out.splitlines()
        wrong = [l for l in lines if l.startswith(("FAILED", "panic", "DIFFERENT"))]
        result = next((json.loads(l[7:]) for l in lines if l.startswith("RESULT ")), None)
        early = result is None
        if early: wrong.append(f"a process of {test} ended with {process.returncode} before its time")
        else: add(total, {**result["ended"], "tried": result["tried"]})
        if wrong: explain(failures, test, seed, part, folder, wrong, lines[-200:] if early else [])
        bad += wrong
    return total, bad, sum(map(processor_seconds, processes))

def explain(failures, test, seed, part, folder, wrong, last):
    """Writes down why a process failed. What it tried last is copied, because the next attack writes over it."""
    tried = os.path.join(folder, f"current-{part}.txt")
    copy = f"{test.split('::')[-1]}-{seed}-{part}.txt"
    if last and os.path.exists(tried): shutil.copyfile(tried, os.path.join(failures, copy))
    else: copy = None
    with open(os.path.join(failures, "why.txt"), "a", encoding="utf-8") as f:
        f.write(f"{test}, seed {seed}, thread {part}\n" + "".join(f"  {l}\n" for l in wrong))
        if copy: f.write(f"  what it tried last is in {copy}\n")
        if last: f.write("  its last lines:\n" + "".join(f"    {l}\n" for l in last))

def add(total, more):
    for k, v in more.items(): total[k] = total.get(k, 0) + v

def known(folder, seconds, threads, seed):
    """Lets the reference compile and run programs, a few thousand for each thread."""
    script = os.path.join(HERE, "reference_fuzz.py")
    made = [subprocess.Popen([sys.executable, script, str(seed * 1000 + t), str(seconds), "3000", os.path.join(folder, f"known-{t}.jsonl")], **QUIET) for t in range(threads)]
    if any([p.wait() for p in made]): raise SystemExit("the reference could not make programs")
    return sum(map(processor_seconds, made))

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--hours", type=float, default=0.1, help="processor time for all attacks together [default: 0.1]")
    ap.add_argument("--threads", type=int, default=max(1, (os.cpu_count() or 2) * 2 // 3))
    ap.add_argument("--seed", type=int, default=random.randrange(1 << 32))
    ap.add_argument("--only", choices=["artifacts", "sources", "reference", "secrets"])
    ap.add_argument("--target-dir", default=os.path.join(ROOT, "target"))
    ap.add_argument("--doom", default=None, help="the doom command [default: the one in --target-dir]")
    a = ap.parse_args()
    folder = tempfile.mkdtemp(prefix="doom-fuzz-")
    failures = os.path.join(folder, "failures")
    exe = ".exe" if os.name == "nt" else ""
    subprocess.run(["cargo", "build", "--release", "--offline", "--target-dir", a.target_dir, "-p", "doom-cli"], cwd=ROOT, check=True)
    built = tests(a.target_dir)
    counts = prepare(a.doom or os.path.join(a.target_dir, "release", "doom" + exe), folder, a.seed)
    print(f"seed {a.seed}, {a.threads} threads, starting from {counts[0]} programs, {counts[1]} in source code and {counts[2]} with secrets", flush=True)
    share = {"artifacts": 0.50, "sources": 0.20, "reference": 0.10, "secrets": 0.20}
    if a.only: share = {a.only: 1.0}
    failed = False
    for name, part in share.items():
        wanted, used, total, bad, seed, busy = a.hours * 3600 * part, 0.0, {}, [], a.seed, 1.0
        while used < wanted and not bad:
            seed += 1
            # Rounds of a quarter of an hour at most, so that little is lost if this is stopped.
            seconds = max(5, min(900, (wanted - used) / a.threads / busy))
            started, spent = time.monotonic(), 0
            if name == "reference":
                spent = known(folder, seconds, a.threads, seed)
                result, bad, more = attack(built["doom_vm"], "fuzz::agrees_with_the_reference", folder, seconds, a.threads, seed, failures)
            elif name == "secrets":
                result, bad, more = attack(built["doom_vm"], "fuzz::a_secret_makes_no_difference", os.path.join(folder, "secrets"), seconds, a.threads, seed, failures)
            elif name == "artifacts":
                result, bad, more = attack(built["doom_vm"], "fuzz::attacks", folder, seconds, a.threads, seed, failures)
            else:
                result, bad, more = attack(built["fuzz"], "attacks", folder, seconds, a.threads, seed, failures)
            used += spent + more
            busy = min(1.0, max(0.1, (spent + more) / (time.monotonic() - started) / a.threads))
            add(total, result)
            print(f"{name}: {used / 3600:.2f} of {wanted / 3600:.2f} processor hours, {json.dumps(total, sort_keys=True)}", flush=True)
        failed |= bool(bad)
        for line in bad[:20]: print("  " + line[:2000])
    if failed:
        print(f"what failed is in {failures}, and why.txt there says how")
        return 1
    shutil.rmtree(folder)
    print("nothing broke a rule")
    return 0

if __name__ == "__main__":
    sys.exit(main())
