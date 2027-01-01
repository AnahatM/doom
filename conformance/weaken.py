#!/usr/bin/env python3
"""Would a test notice if a check was gone? Weakens the checks of the trusted part one by one in a copy, and runs the tests that reach them.

    python3 conformance/weaken.py --show                       # only lists the checks
    python3 conformance/weaken.py --work /work --alone         # weakens each of them, for hours; run it again to go on after a stop
    python3 conformance/weaken.py --work /work --report

All checks get a switch in one build, and WEAKEN=7 in the environment weakens number 7. First each test runs once with nothing weakened and
writes down which checks it reaches. A test that never reaches a check cannot notice that it is missing, so only the others run for it: first those
that noticed something in the same file or expect the same code, then the rest, until one fails. It has to fail twice, and to pass again without the
switch. What nobody notices is a survivor, and a person has to find out why.

RUN THIS ONLY IN A CONTAINER WITHOUT A NETWORK. A weakened check does what it should forbid: it opens a port for everybody, asks any address,
or writes outside of its folder. --alone says that this is such a place:

    docker run --init --network none --cpus 8 --memory 8g --cap-add SYS_ADMIN --cap-add NET_ADMIN --security-opt apparmor=unconfined \\
        -v .:/src:ro -v weaken:/work -v ~/.cargo/registry:/usr/local/cargo/registry rust:1.94-bookworm \\
        python3 /src/conformance/weaken.py --work /work --alone --jobs 16

The rights are for a network of its own for each of the programs that run side by side, so that none meets the port of another one.
"""
import argparse, collections, ctypes, glob, json, multiprocessing, os, queue, random, re, shutil, signal, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from weaken_find import checks, with_switches

# The trusted part, and the rules of the compiler about labels and routes. (files, whether they are about labels)
PARTS = (("doom-judge/src/*.rs", False), ("doom-vm/src/*.rs", False), ("doom-code/src/*.rs", False),
         ("doom-check/src/labels*.rs", True), ("doom-check/src/routes.rs", True), ("doom-check/src/flaws.rs", True), ("doom-check/src/migrations.rs", True))
# Here an early return can turn somebody away, whatever it returns.
TURNS = re.compile(r"/(serve|login|account|live|connected|private|proxy|files|upload|operations|sessions|request|gate|post)\w*\.rs$")
SWITCH = '''
#[doc(hidden)]
pub fn weak(n: u32) -> bool {
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::LazyLock;
    static CHOSEN: LazyLock<Option<u32>> = LazyLock::new(|| std::env::var("WEAKEN").ok()?.parse().ok());
    static SEEN: LazyLock<Option<(std::path::PathBuf, Vec<AtomicBool>)>> = LazyLock::new(|| {
        Some((std::env::var_os("WEAKEN_SEEN")?.into(), (0..10_000).map(|_| AtomicBool::new(false)).collect()))
    });
    if let Some((path, seen)) = &*SEEN {
        if !seen[n as usize].swap(true, Ordering::Relaxed) {
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
                let _ = file.write_all(format!("{n}\\n").as_bytes());
            }
        }
    }
    *CHOSEN == Some(n)
}
'''

def find(root):
    """Every check: its number, file, kind, line and text, and what is put around it."""
    out = []
    for pattern, labels in PARTS:
        for path in sorted(glob.glob(os.path.join(root, "crates", pattern))):
            file = os.path.relpath(path, root).replace("\\", "/")
            if re.search(r"tests?\.rs$|fuzz", file): continue
            out += [{"file": file, "kind": k, "line": line, "text": text, "puts": puts} for k, line, text, puts in checks(open(path, encoding="utf-8", newline="").read(), labels, bool(TURNS.search(file)))]
    return [{"n": n, **c} for n, c in enumerate(out, 1)]

def build(work, every, out):
    """Puts the switches in and builds. A check whose switch does not compile is left out. Returns those that are in."""
    copy = os.path.join(work, "copy")
    env = {**os.environ, "CARGO_TARGET_DIR": os.path.join(work, "target"), "CARGO_PROFILE_DEV_OPT_LEVEL": "1", "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_INCREMENTAL": "1"}
    texts = {}
    for c in every:
        if c["file"] not in texts: texts[c["file"]] = open(os.path.join(ROOT, c["file"]), encoding="utf-8", newline="").read()
    lib = "crates/doom-code/src/lib.rs"; texts.setdefault(lib, open(os.path.join(ROOT, lib), encoding="utf-8", newline="").read())
    for turn in range(300):
        for file, text in texts.items():
            some = [(c["n"], (c["kind"], c["line"], c["text"], c["puts"])) for c in every if c["file"] == file and c["n"] not in out]
            name, none = ("crate::weak" if "/doom-code/" in file else "doom_code::weak"), {"doom-check": "0", "doom-vm": "crate::value::Label::NONE"}.get(file.split("/")[1], "Default::default()")
            text = with_switches(text, some, name, none) + (SWITCH if file == lib else "")
            path = os.path.join(copy, file)
            if open(path, encoding="utf-8", newline="").read() != text: open(path, "w", encoding="utf-8", newline="").write(text)
        done = subprocess.run(["cargo", "check", "--offline", "--workspace", "--message-format=json"], cwd=copy, env=env, capture_output=True, encoding="utf-8")
        if done.returncode == 0: break
        wrong = set()
        for line in done.stdout.splitlines():
            m = json.loads(line).get("message")
            if not isinstance(m, dict) or m.get("level") != "error": continue
            for span in filter(lambda span: span["is_primary"], m["spans"]):
                # What a macro of the library says is wrong is wrong where it was called.
                while not os.path.exists(os.path.join(copy, span["file_name"])) and span.get("expansion"): span = span["expansion"]["span"]
                if not os.path.exists(os.path.join(copy, span["file_name"])): continue
                text = open(os.path.join(copy, span["file_name"]), "rb").read()
                places = [(int(n), text.index(b"/*%s<*/" % n), text.index(b"/*%s>*/" % n)) for n in re.findall(rb"/\*(\d+)<\*/", text)]
                # The smallest switch around what is wrong, or else the first one in it, or the last one before it.
                around = sorted((to - at, n) for n, at, to in places if at <= span["byte_start"] and span["byte_end"] <= to + 8)
                inside = [(at, n) for n, at, to in places if span["byte_start"] <= at < span["byte_end"]]
                before = [(-at, n) for n, at, to in places if at < span["byte_start"]]
                wrong |= {n for _, n in (around or sorted(inside) or sorted(before))[:1]}
        print(f"  round {turn + 1}: {len(wrong)} switches do not compile", flush=True)
        if not wrong - out: sys.exit(done.stderr[-3000:])
        out |= wrong
    else: sys.exit("it does not compile")
    built = subprocess.run(["cargo", "test", "--offline", "--workspace", "--no-run", "--message-format=json"], cwd=copy, env=env, stdout=subprocess.PIPE, encoding="utf-8")
    if built.returncode: sys.exit("the tests do not build")
    exes = {}
    for line in built.stdout.splitlines():
        m = json.loads(line)
        if m.get("executable") and m["profile"]["test"]: exes[m["executable"]] = os.path.dirname(m["manifest_path"])
    subprocess.run(["cargo", "build", "--offline"], cwd=copy, env=env, check=True)
    return [c for c in every if c["n"] not in out], exes

def tests(work, exes):
    """Every test: one of Rust, one conformance case, or a whole suite of another kind."""
    copy, doom, out = os.path.join(work, "copy"), os.path.join(work, "target", "debug", "doom"), []
    for exe, folder in exes.items():
        listed = subprocess.run([exe, "--list", "--format", "terse"], capture_output=True, encoding="utf-8", cwd=folder).stdout
        part = os.path.basename(exe).rsplit("-", 1)[0]
        out += [["rust", f"{part}: {line[:-6]}", exe, line[:-6], folder] for line in listed.splitlines() if line.endswith(": test")]
    for path in sorted(glob.glob(os.path.join(copy, "conformance", "*.json"))):
        file, cases = os.path.basename(path), cases_of(path)
        out += [["case", f"{file}: {c['name']} ({n})", path, n, sorted(set(re.findall(r"\b[BJRL]0\d\d\b", json.dumps(c))))] for n, c in enumerate(cases)]
    python = [sys.executable]
    out += [["suite", name, command, "examples/attack.py" in command] for name, command in (
        ("patterns", python + ["conformance/patterns.py", "--doom", doom]), ("attacks", python + ["examples/attack.py", "--doom", doom]),
        ("interop", python + ["conformance/interop.py", "--a", f"{sys.executable} {copy}/reference/doom.py", "--b", doom, "--typed-b"]),
        ("examples", [doom, "test", "examples/notes_test.doom"]))]
    return out

def cases_of(path):
    """The cases of a file as all.py runs them: these two know static types."""
    import run
    if not isinstance(held := json.load(open(path, encoding="utf-8")), dict) or not isinstance(held.get("cases"), list): return []
    return run.load_cases(path, os.path.basename(path) in ("cases.json", "strict.json"))

# Tests for one process.
ENOUGH = 300

class Late(Exception): pass

def ran(command, limit, **options):
    """Whether a command failed, and why. What it started ends with it."""
    p = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True, **options)
    try: said = p.communicate(timeout=limit)[0].decode("utf-8", "replace")
    except (subprocess.TimeoutExpired, Late): said = None
    finally:
        try: os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError: pass
        p.wait()
    if said is None: return "took too long"
    if p.returncode == 0: return None
    lines = [l for l in said.splitlines() if "panicked at" in l or l.startswith(("FAIL", "MISS", "  FAIL"))]
    return (lines or said.splitlines()[-1:] or ["failed"])[0][:200]

def one(work, test, weaken, limit, seen=None):
    """Runs a test with a check weakened, or none. Returns why it failed or None, and how long it took."""
    os.environ.pop("WEAKEN", None); os.environ.pop("WEAKEN_SEEN", None)
    if weaken: os.environ["WEAKEN"] = str(weaken)
    if seen: os.environ["WEAKEN_SEEN"] = seen
    own = tempfile.mkdtemp(dir=os.path.join(work, "tmp")); began = time.monotonic()
    os.environ["TMPDIR"] = os.environ["HOME"] = own; tempfile.tempdir = None
    try:
        if test[0] == "rust": why = ran([test[2], "--exact", test[3], "--test-threads", "1"], limit, cwd=test[4])
        elif test[0] == "suite": why = ran(test[2], limit * 2, cwd=os.path.join(work, "copy"))
        else:
            def late(*_): raise Late()
            signal.signal(signal.SIGALRM, late); signal.setitimer(signal.ITIMER_REAL, limit)
            try: why = RUN.run_case([os.path.join(work, "target", "debug", "doom")], CASES[test[2]][test[3]], True)
            except Late: why = "took too long"
            except Exception as e: why = f"{type(e).__name__}: {e}"[:200]
            finally: signal.setitimer(signal.ITIMER_REAL, 0)
    finally:
        os.environ["TMPDIR"] = os.path.join(work, "tmp"); tempfile.tempdir = None; shutil.rmtree(own, ignore_errors=True)
    return why and why[:200], time.monotonic() - began

def worker(work, todo, done):
    """One process with a network of its own, so that fixed ports of the same test do not meet."""
    global RUN, CASES
    import resource
    os.nice(10); resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    if ctypes.CDLL(None).unshare(0x40000000) == 0:
        import fcntl, socket, struct
        with socket.socket() as s: fcntl.ioctl(s, 0x8914, struct.pack("16sH14x", b"lo", 1 | 64))
    import run as RUN
    CASES = {p: cases_of(p) for p in glob.glob(os.path.join(work, "copy", "conformance", "*.json"))}
    ran_so_far = 0
    # After many cases a process has threads and files that nobody closes. Then tests fail that are good, so a new one takes over.
    while ran_so_far < ENOUGH and (task := todo.get()) is not None:
        what, args = task
        if what == "reach":
            test = args; seen = os.path.join(work, "tmp", f"seen{os.getpid()}")
            if os.path.exists(seen): os.remove(seen)
            why, took = one(work, test, None, 300, seen)
            if why: why, took = one(work, test, None, 300, seen)
            reached = sorted({int(x) for x in open(seen).read().split()}) if os.path.exists(seen) else []
            ran_so_far += 1
            done.put(("reach", {"t": test[1], "failed": why, "took": round(took, 3), "reached": reached}))
        else:
            n, order = args; tried, found, unsure = 0, None, []
            for test, usual in order:
                limit = max(20, usual * 15); tried += 1
                why, _ = one(work, test, n, limit)
                if not why: continue
                # A second time, and once without, so that no accident counts. What could not be made sure is written down.
                again, plain = one(work, test, n, limit)[0], one(work, test, None, limit)[0]
                if again and not plain: found = (test[1], why); break
                unsure.append([test[1], why, again, plain])
            ran_so_far += tried
            done.put(("weak", {"n": n, "tried": tried, "of": len(order), "by": found and found[0], "why": found and found[1], "unsure": unsure[:20]}))

def lines(path): return [json.loads(l) for l in open(path, encoding="utf-8")] if os.path.exists(path) else []

def go(work, jobs, tasks, path):
    """Gives tasks to the workers until there are none. `tasks` is asked for the next one only when somebody is free."""
    todo, done = multiprocessing.Queue(), multiprocessing.Queue()
    def begin(): p = multiprocessing.Process(target=worker, args=(work, todo, done)); p.start(); return p
    all_of = [begin() for _ in range(jobs)]
    open_ones, began, count = 0, time.monotonic(), 0
    with open(path, "a", encoding="utf-8") as out:
        def give():
            nonlocal open_ones
            if (task := next(tasks, None)) is not None: todo.put(task); open_ones += 1
        for _ in range(jobs): give()
        while open_ones:
            for i, p in enumerate(all_of):
                if p.exitcode: sys.exit("a worker broke down; run this again to go on")
                if p.exitcode == 0: all_of[i] = begin()
            try: _, result = done.get(timeout=5)
            except queue.Empty: continue
            open_ones -= 1; count += 1
            out.write(json.dumps(result) + "\n"); out.flush(); NEWS(result); give()
            if count % 100 == 0: print(f"  {count} in {time.monotonic() - began:.0f} s", flush=True)
    for _ in all_of: todo.put(None)
    for p in all_of: p.join()

def NEWS(_): pass

def main():
    global NEWS
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", help="folder for the copy, the build and what was found")
    ap.add_argument("--jobs", type=int, default=8)
    ap.add_argument("--sample", type=int, help="only so many of the checks, drawn at random")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--checks", help="only the checks with these numbers, separated by commas, also if they were weakened before")
    ap.add_argument("--again", action="store_true", help="build again and try the survivors once more, after tests were added")
    for flag in ("--show", "--report", "--alone"): ap.add_argument(flag, action="store_true")
    a = ap.parse_args()
    if a.show:
        every = find(ROOT)
        for c in every: print(f"{c['file']}:{c['line']}  {c['kind']}  {c['text']}")
        return print(len(every), dict(collections.Counter(c["kind"] for c in every)))
    if not a.work: sys.exit("give --work, or --show")
    work = os.path.abspath(a.work); at = lambda name: os.path.join(work, name)
    if a.report: return report(at)
    if not a.alone or os.name == "nt": sys.exit("a weakened check does what it should forbid. Run this in a container without a network, and say so with --alone")
    os.makedirs(at("tmp"), exist_ok=True)
    old = json.load(open(at("plan.json"))) if os.path.exists(at("plan.json")) else None
    if old is None or a.again:
        shutil.copytree(ROOT, at("copy"), dirs_exist_ok=True, ignore=shutil.ignore_patterns("target", ".git", "node_modules"))
        every = find(ROOT); print(len(every), "checks", flush=True)
        if old:
            # Only the tests may be others. What did not compile then is not tried again.
            if [[c["file"], c["text"]] for c in every] != old["all"]: sys.exit("the checks are not the same any more; begin with a new --work")
            os.path.exists(at("reach.jsonl")) and os.remove(at("reach.jsonl"))
        some, exes = build(work, every, {c["n"] for c in every} - {c["n"] for c in old["checks"]} if old else set()); print(len(some), "have a switch", flush=True)
        json.dump({"all": [[c["file"], c["text"]] for c in every], "checks": some, "tests": tests(work, exes)}, open(at("plan.new"), "w")); os.rename(at("plan.new"), at("plan.json"))
    plan = json.load(open(at("plan.json"))); some, all_tests = plan["checks"], plan["tests"]
    known = {r["t"] for r in lines(at("reach.jsonl"))}
    if missing := [t for t in all_tests if t[1] not in known]:
        print(len(missing), "tests run once to see what they reach", flush=True)
        go(work, a.jobs, iter([("reach", t) for t in missing]), at("reach.jsonl"))
    reach = lines(at("reach.jsonl")); good = [r for r in reach if not r["failed"]]
    print(f"{len(reach) - len(good)} tests fail here with nothing weakened, and are not used", flush=True)
    who = collections.defaultdict(list)
    for r in good:
        for n in r["reached"]: who[n].append(r)
    results = {r["n"]: r for r in lines(at("weak.jsonl"))}
    chosen = random.Random(a.seed).sample(some, a.sample) if a.sample else some
    if a.checks: chosen = [c for c in some if c["n"] in map(int, a.checks.split(","))]; results = {n: r for n, r in results.items() if n not in {c["n"] for c in chosen}}
    left = [c for c in chosen if c["n"] not in results or a.again and not results[c["n"]]["by"]]
    random.Random(a.seed).shuffle(left); print(len(left), "checks to weaken", flush=True)
    named = {t[1]: t for t in all_tests}; useful = collections.defaultdict(collections.Counter); file_of = {c["n"]: c["file"] for c in some}
    def NEWS(r):
        if r["by"] is not None: useful[file_of[r["n"]]][r["by"]] += 1
    for r in results.values(): NEWS(r)
    def tasks():
        for c in left:
            code = set(re.findall(r"\b[BJRL]0\d\d\b", c["text"])); unit = c["file"].split("/")[1].replace("-", "_")
            def key(r):
                t = named[r["t"]]
                same = t[0] == "case" and bool(code & set(t[4])) or t[0] == "rust" and unit in t[1]
                return (t[0] == "suite", -useful[c["file"]][r["t"]], not same, r["took"] + len(r["reached"]) / 2000)
            yield "weak", (c["n"], [(named[r["t"]], r["took"]) for r in sorted(who[c["n"]], key=key)])
    go(work, a.jobs, tasks(), at("weak.jsonl"))
    report(at)

def report(at):
    plan = json.load(open(at("plan.json"))); by_n = {c["n"]: c for c in plan["checks"]}; results = {r["n"]: r for r in lines(at("weak.jsonl"))}
    noticed = [r for r in results.values() if r["by"] is not None]; kind_of = collections.Counter({t[1]: t[0] for t in plan["tests"]}.get(r["by"], "?") for r in noticed)
    print(f"{len(plan['all'])} checks found, {len(by_n)} have a switch, {len(results)} were weakened, {len(noticed)} of these noticed: by {dict(kind_of)}")
    for kind, count in collections.Counter(by_n[n]["kind"] for n in results).most_common(): print(f"  {kind:9}{count:5}, not noticed {sum(1 for r in results.values() if r['by'] is None and by_n[r['n']]['kind'] == kind)}")
    for r in sorted((r for r in results.values() if r["by"] is None), key=lambda r: r["n"]):
        c = by_n[r["n"]]; print(f"{r['n']:5} {c['file']}:{c['line']}  {c['kind']}  reached by {r['of']}  {c['text']}" + (f"  UNSURE {r['unsure'][:2]}" if r.get("unsure") else ""))

if __name__ == "__main__": main()
