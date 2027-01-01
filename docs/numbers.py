#!/usr/bin/env python3
"""The numbers in the texts that change with the project: counts them, and writes them where they stand.

    python3 docs/numbers.py             # after cargo build --release: writes them
    python3 docs/numbers.py --check     # only looks, with exit code 1 if one is old
    python3 docs/numbers.py --list      # every place, with those that somebody writes by hand

What cannot be counted is measured for a release and kept in docs/measured.json: the speed by docs/compare/measure.py, and the
random attacks by this command, which reads what conformance/fuzz.py said:

    python3 docs/numbers.py --fuzz fuzz.log --proved 1000000

As long as a number was not measured for the version in Cargo.toml, TODO-RELEASE stands in its place in the paper.
"""
import argparse, glob, json, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

def cases():
    """Every case of the conformance suites."""
    found = (json.load(open(p, encoding="utf-8")).get("cases") for p in glob.glob(os.path.join(ROOT, "conformance", "*.json")))
    return f"{sum(len(c) for c in found if isinstance(c, list)):,}"

def last(script, pattern):
    """The number that a script says at its end."""
    done = subprocess.run([sys.executable, os.path.join(ROOT, *script.split("/"))], capture_output=True, text=True, encoding="utf-8", errors="replace")
    found = re.findall(pattern, done.stdout + done.stderr)
    return found[-1] if found and not done.returncode else sys.exit(f"{script} did not succeed:\n{(done.stdout + done.stderr)[-500:]}")

def read(path): return open(os.path.join(ROOT, path), encoding="utf-8", newline="").read()

def suites():
    return {os.path.basename(p)[:-5]: len(c) for p in glob.glob(os.path.join(ROOT, "conformance", "*.json")) if isinstance(c := json.load(open(p, encoding="utf-8")).get("cases"), list)}

# The rows of the paper, which has no room for every file.
GROUPS = {
    "Core language and static types": ("cases", "strict", "types"),
    "Short forms, enums and attributes": ("syntax", "forms"),
    "Modules, signatures and deployment": ("modules", "dependencies", "signing", "deploy"),
    "Known flaws, records and secrets": ("flaws", "lines", "records", "secrets"),
    "Who is signed in": ("people", "people2", "joined"),
    "Contracts": ("contracts", "contracts2"),
    "Web server, files, jobs and requests side by side": ("server", "files", "jobs", "parallel"),
    "Live pages": ("live",),
    "Accounts and e-mail": ("accounts",),
    "JSON, tools for agents, questions to models": ("connected",),
    "Texts, lists, dates, uploads and other servers": ("library", "library2", "text", "time", "uploads", "outside"),
    "Tables and migrations": ("data",),
    "Running a server": ("operations",),
    "Tools, and what larger programs missed": ("tools", "everyday", "noticed"),
}

def group(name):
    all_ = suites()
    if left := set(all_) - {s for g in GROUPS.values() for s in g}: sys.exit(f"these suites are in no row of the paper: {', '.join(sorted(left))}. Correct GROUPS in docs/numbers.py")
    return f"{sum(all_[s] for s in GROUPS[name]):,}"

def rust_tests():
    done = subprocess.run(["cargo", "test", "--release", "--workspace", "--", "--list"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return f"{len(re.findall(r': test$', done.stdout, re.M)):,}" if not done.returncode else sys.exit(done.stderr[-800:])

LINES = {}

def count_lines():
    """{crate: [lines of the program, lines of tests]}, without empty lines and comments."""
    if LINES: return LINES
    for crate in sorted(os.listdir(os.path.join(ROOT, "crates"))):
        files = {os.path.normpath(p): read(p) for p in glob.glob(os.path.join(ROOT, "crates", crate, "**", "*.rs"), recursive=True) if "target" not in p}
        tests = {p for p in files if f"{os.sep}tests{os.sep}" in p}
        more = True
        # A file is a test if a module names it below #[cfg(test)], or if a file of tests does.
        while more:
            more = False
            for path, text in files.items():
                for m in re.finditer(r'((?:^[ \t]*#\[[^\n]*\]\s*\n)*)^[ \t]*(?:pub(?:\([a-z]+\))? )?mod (\w+);', text, re.M):
                    if "cfg(test)" not in m[1] and path not in tests: continue
                    named = re.search(r'path = "([^"]+)"', m[1])
                    here, own = os.path.dirname(path), os.path.splitext(os.path.basename(path))[0]
                    inside = here if own in ("mod", "lib", "main") else os.path.join(here, own)
                    options = [os.path.join(here, named[1])] if named else [os.path.join(inside, m[2] + ".rs"), os.path.join(inside, m[2], "mod.rs")]
                    for o in map(os.path.normpath, options):
                        if o in files and o not in tests: tests.add(o); more = True
        counts = [0, 0]
        for path, text in files.items():
            inside = path in tests
            for block in re.split(r"(^#\[cfg\(test\)\]\n(?:#.*\n)*mod \w+ \{\n.*?^\}\n)", text, flags=re.M | re.S):
                own = [l for l in map(str.strip, block.split("\n")) if l and not l.startswith("//")]
                counts[inside or block.startswith("#[cfg(test)]")] += len(own)
        LINES[crate] = counts
    return LINES

def lines(*crates): return f"{sum(count_lines()[c][0] for c in crates):,}"
def hundreds(n): return f"{round(int(n), -2):,}"
def rate(n): return f"{n:.0f}" if n < 100 else f"{round(n, -1):,.0f}" if n < 1000 else hundreds(n)
WAYS, VISITORS = ("side by side", "one after the other"), (1, 4, 16)
ALL = ("doom-syntax", "doom-check", "doom-code", "doom-judge", "doom-vm", "doom-cli")
TRUSTED = ("doom-code", "doom-judge", "doom-vm")

def libraries():
    done = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8")
    return str(sum(p["source"] is not None for p in json.loads(done.stdout)["packages"]))

def words(path, digits=-2): return f"{round(sum(bool(re.search(r'\w', w)) for w in read(path).split()), digits):,}"

# ---- what was measured

MEASURED = os.path.join(ROOT, "docs", "measured.json")
VERSION = re.search(r'^version = "([^"]+)"', open(os.path.join(ROOT, "Cargo.toml"), encoding="utf-8").read(), re.M)[1]
OPEN = "TODO-RELEASE"

def kept(): return json.load(open(MEASURED, encoding="utf-8")) if os.path.exists(MEASURED) else {}

def measured(part, take):
    """A fact from docs/measured.json, or None if this version was not measured."""
    def fact():
        found = kept().get(part, {})
        if found.get("version") != VERSION: return None
        try: return take(found)
        # A compiler that was missing then, or an attack that was left out.
        except (KeyError, IndexError): return None
    return fact

ms = lambda n: f"{n:,.0f}"
one = lambda n: f"{n:.1f}"
short = lambda n: f"{n:.2f}" if n < 1 else one(n)
fuzz = lambda take: measured("fuzz", take)
attacks = lambda f: [f[k] for k in ("artifacts", "sources", "reference", "secrets")]
SIZES = ("145", "1405", "7005", "21005")
share = lambda pair: max(0, round(100 * (pair[0] - pair[1]) / pair[0]))
LABELS = ("fib", "collatz", "page", "data")
TASKS = ("hello", "fib", "collatz", "page", "data")
COUNT = ("none", "one", "two", "three", "four", "each")
# Whoever is ahead by less than this may be behind the next time.
CLEARLY = 0.97

# ---- sentences that depend on what was measured

def ahead(x, all_="each of our five", some="{} of our five"):
    """How many of the five tasks need clearly less time in Doom than in Python."""
    n = sum(x[t]["Doom"] < x[t]["Python"] * CLEARLY for t in TASKS)
    return (all_ if n == len(TASKS) else some.format(COUNT[n])) + " small tasks"

def beside_python(w):
    """What a page with a query takes beside Python. Two measurements of the same thing can differ by a tenth."""
    doom, python = (w["one"][f"{l} /people/city7"] for l in ("Doom", "Python"))
    # As the numbers beside it are written, so that a reader can check it.
    apart = short(abs(float(short(doom)) - float(short(python))))
    if abs(doom - python) <= python / 10: return "about as long as in Python"
    return f"{apart} ms {'more' if doom > python else 'less'} than in Python"

def copy(l):
    """How much faster Doom with empty labels is. Less than 2% can be chance."""
    most = max(share(l[t]) for t in LABELS)
    return "not measurably faster" if most < 2 else f"up to {most}% faster"

FACTS = {
    "cases": cases,
    "attacks on the examples": lambda: last("examples/attack.py", r"(\d+) of \d+ attacks stopped"),
    "Rust tests": rust_tests,
    "Rust libraries": libraries,
    "lines of Rust": lambda: hundreds(sum(count_lines()[c][0] for c in ALL)),
    "lines of tests": lambda: hundreds(sum(c[1] for c in count_lines().values())),
    "trusted lines": lambda: hundreds(sum(count_lines()[c][0] for c in TRUSTED)),
    "words of docs/short.md": lambda: words("docs/short.md"),
    "words of SPEC.md": lambda: words("SPEC.md", -3),
    **{f"cases: {g}": (lambda g=g: group(g)) for g in GROUPS},
    **{f"lines: {c}": (lambda c=c: lines(c)) for c in ALL},
    "hours of attacks": fuzz(lambda f: ms(int(sum(a[0] for a in attacks(f))))),
    "programs in attacks": fuzz(lambda f: f"{sum(a[1] for a in attacks(f)) // 1_000_000:,} million"),
    "programs that attacks begin with": fuzz(lambda f: f"{f['from'][0]:,}"),
    "sources that attacks begin with": fuzz(lambda f: f"{f['from'][1]:,}"),
    "programs beside the prover": fuzz(lambda f: f"{f['proved']:,}" if "proved" in f else None),
    **{f"hours: {k}": fuzz(lambda f, k=k: one(f[k][0])) for k in ("artifacts", "sources", "reference", "secrets")},
    **{f"tried: {k}": fuzz(lambda f, k=k: f"{f[k][1]:,}") for k in ("artifacts", "sources", "reference", "secrets")},
    **{f"ms to build {n} lines": measured("builds", lambda b, n=n: ms(b[n][0])) for n in SIZES},
    **{f"ms to judge {n} lines": measured("builds", lambda b, n=n: ms(b[n][1])) for n in SIZES},
    **{f"rounds: {part}": measured(part, lambda m: str(m["rounds"])) for part in ("tasks", "labels", "web")},
    "ms to start doom": measured("builds", lambda b: ms(b["start"])),
    **{f"ms: {t} in {l}": measured("tasks", lambda x, t=t, l=l: ms(x[t][l])) for t in TASKS for l in ("Python", "Doom", "Java", "C#")},
    **{f"ms: {l} {p}": measured("web", lambda w, l=l, p=p: short(w["one"][f"{l} {p}"])) for l in ("Doom", "Python", "Python alone") for p in ("/hello", "/people/city7")},
    **{f"{what}, {way}, {n} at once": measured("web", lambda w, at=at, what=what, way=way: rate(w["many"][f"Doom, {what}, {way}"][at]))
       for what in ("1,000 rows", "while one waits") for way in WAYS for at, n in enumerate(VISITORS)},
    **{f"pages with a query a second for {n} in {l}": measured("web", lambda w, at=at, l=l: rate(w["many"][l][at])) for l in ("Doom", "Python") for at, n in enumerate(VISITORS)},
    "% more than Python for long pages": measured("tasks", lambda x: str(round(100 * (x["page"]["Doom"] / x["page"]["Python"] - 1)))),
    "tasks before Python": measured("tasks", ahead),
    "tasks before Python, short": measured("tasks", lambda x: ahead(x, "five", "{} of five")),
    "the copy with empty labels": measured("labels", copy),
    "a page with a query beside Python": measured("web", beside_python),
    **{f"ms: {t} with labels": measured("labels", lambda l, t=t: ms(l[t][0])) for t in LABELS},
    **{f"ms: {t} without labels": measured("labels", lambda l, t=t: ms(l[t][1])) for t in LABELS},
    **{f"times as long with labels: {t}": measured("labels", lambda l, t=t: one(l[t][0] / l[t][1])) for t in ("fib", "collatz")},
}

N = r"([\d,.]+(?: million)?|TODO-RELEASE)"
# A sentence, or a part of one, that follows from the numbers.
SAID = r"([^\n]+?)"
PAPER = "docs/paper.md"
FAST = "docs/performance.md"
def row(head, *facts, cells=2, path=PAPER):
    """Places in the row of a table that begins with this one and has so many cells behind it."""
    cell = r"[^|\n]*\|"
    return [(path, r"^\| " + re.escape(head) + r" \|" + cell * n + " " + N + r"(?: ms)? \|" + cell * (cells - n - 1) + "$", fact) for n, fact in enumerate(facts)]

# A file, what stands around the number, and what is counted.
PLACES = [
    (PAPER, rf"^\| Task, median of {N} rounds in ms \| Python", "rounds: tasks"), (PAPER, rf"^\| Task, median of {N} rounds in ms \| Doom", "rounds: labels"),
    (PAPER, rf"the middle of the best third of {N} rounds", "rounds: web"), (FAST, rf"each number is the\s+median of {N} rounds", "rounds: tasks"),
    (FAST, rf"the middle of the best third of {N} rounds", "rounds: web"), ("docs/compare/README.md", rf"Each number is the median of {N} rounds", "rounds: tasks"),
    ("docs/compare/README.md", rf"the middle of the best third of {N} rounds", "rounds: web"),
    ("README.md", r"conformance-([\d%C]+)_cases", "cases"),
    ("README.md", r'alt="([\d,]+) conformance cases"', "cases"),
    ("README.md", r'alt="(\d+) of \d+ attacks stopped"', "attacks on the examples"),
    ("README.md", r'alt="\d+ of (\d+) attacks stopped"', "attacks on the examples"),
    ("docs/security.md", r"([\d,]+) conformance cases", "cases"),
    ("docs/security.md", r"`examples/attack.py`: (\d+) attacks", "attacks on the examples"),
    ("docs/assets/draw.py", r'"(\d+) of \d+ attacks stopped"', "attacks on the examples"),
    ("docs/assets/draw.py", r'"\d+ of (\d+) attacks stopped"', "attacks on the examples"),
    (PAPER, rf"All {N} cases pass", "cases"),
    (PAPER, rf"In addition {N} Rust tests", "Rust tests"),
    (PAPER, rf"about {N} lines without tests", "lines of Rust"),
    (PAPER, rf"about {N} lines of tests", "lines of tests"),
    (PAPER, rf"trusted part has about {N} lines", "trusted lines"),
    (PAPER, rf"plus the {N} Rust libraries", "Rust libraries"),
    (PAPER, rf"on one page of about {N} words", "words of docs/short.md"),
    (PAPER, rf"the specification has about {N} words", "words of SPEC.md"),
    *[place for g in GROUPS for place in row(g, f"cases: {g}", cells=1)],
    *row("Lexer, parser, formatter", "lines: doom-syntax"), *row("Types, labels, known flaws, proofs", "lines: doom-check"), *row("Bytecode and shared rules", "lines: doom-code"),
    *row("Judge", "lines: doom-judge"), *row("Runtime and standard library", "lines: doom-vm"), *row("Command line and editor server", "lines: doom-cli"),
    (PAPER, rf"^\*\*Abstract.*? In {N} processor hours", "hours of attacks"),
    (PAPER, rf"random attacks with {N} changed programs, no program", "programs in attacks"),
    (PAPER, rf"^\*\*Abstract.*? with a database query in {N} ms", "ms: Doom /people/city7"),
    (PAPER, rf"starts from the {N} compiled programs", "programs that attacks begin with"),
    (PAPER, rf"compiled programs and {N} sources", "sources that attacks begin with"),
    (PAPER, rf"In {N} programs, nothing that it called proved", "programs beside the prover"),
    *row("Changed compiled programs, with web requests", "hours: artifacts", "tried: artifacts", cells=3), *row("Changed source code", "hours: sources", "tried: sources", cells=3),
    *row("Comparison with the Python implementation", "hours: reference", "tried: reference", cells=3), *row("Each program twice, with two secrets", "hours: secrets", "tried: secrets", cells=3),
    (PAPER, rf"A program of 1,405 lines builds in {N} ms", "ms to build 1405 lines"),
    (PAPER, rf"A program of 21,005 lines builds in {N} ms", "ms to build 21005 lines"),
    *[place for n in SIZES for place in row(f"{int(n):,} lines", f"ms to build {n} lines", f"ms to judge {n} lines")],
    (PAPER, rf"Starting `doom` alone takes {N} ms", "ms to start doom"),
    *row("Start and print one word", "ms: hello in Python", "ms: hello in Doom"), *row("Recursion: the 32nd Fibonacci number, 7 million calls", "ms: fib in Python", "ms: fib in Doom"),
    *row("Whole numbers: longest Collatz sequence below 100,000", "ms: collatz in Python", "ms: collatz in Doom"),
    *row("200 web pages with 1,000 escaped lines each", "ms: page in Python", "ms: page in Doom"),
    *row("10,000 rows into SQLite and 10,000 searches", "ms: data in Python", "ms: data in Doom"),
    (PAPER, rf"task with the database, Doom needs {N} ms", "ms: data in Doom"), (PAPER, rf"Java {N} and C#", "ms: data in Java"), (PAPER, rf" and C# {N} ms", "ms: data in C#"),
    (PAPER, rf"^Doom answers a web page with a database query in {N} ms", "ms: Doom /people/city7"),
    (PAPER, rf"a plain page takes {N} ms in Doom", "ms: Doom /hello"), (PAPER, rf"page with a query for 20 rows takes {N} ms", "ms: Doom /people/city7"),
    (PAPER, rf"Python needs {N} ms and", "ms: Python /hello"), (PAPER, rf"Python needs [^ ]+ ms and {N} ms", "ms: Python /people/city7"),
    (PAPER, rf"not meant for the open network, needs {N} ms", "ms: Python alone /people/city7"), (FAST, rf"^needs {N} ms for the page", "ms: Python alone /people/city7"),
    *row("Pages of 1,000 rows in one second", *(f"1,000 rows, side by side, {n} at once" for n in VISITORS), cells=3),
    (PAPER, rf"^\*\*Abstract.*?It answers a web page with a database query in \S+ ms, finishes {SAID} faster than Python", "tasks before Python"),
    (PAPER, rf"^Doom answers a web page.*? and it finishes {SAID} faster than Python", "tasks before Python"),
    (PAPER, rf"The page with the query takes {SAID}\. The small server", "a page with a query beside Python"),
    *[(path, rf"16 visitors at once, Doom answers {N} such pages", "pages with a query a second for 16 in Doom") for path in (PAPER, FAST)],
    *[(path, rf"16 visitors at once, Doom answers \S+ such pages a second and Python {N} of them", "pages with a query a second for 16 in Python") for path in (PAPER, FAST)],
    (FAST, rf"and it finishes {SAID} before Python does", "tasks before Python"),
    *[(path, rf"for long pages it needs {N}% more time than Python", "% more than Python for long pages") for path in (PAPER, FAST)],
    ("site/pages.py", rf"checks the label of every value and is still faster than Python in {SAID}\. The numbers", "tasks before Python, short"),
    (PAPER, rf"^\*\*Abstract.*? whose labels are all empty is {SAID}\. The same labels", "the copy with empty labels"),
    (PAPER, rf"In all four tasks, the copy is {SAID}\. All labels", "the copy with empty labels"),
    (FAST, rf"^A copy of Doom whose labels are all empty is {SAID} in the same tasks", "the copy with empty labels"),
    (FAST, rf"A page with a query takes {SAID}, with a new connection", "a page with a query beside Python"),
    *[place for name, what, way in (("A page of 1,000 rows, side by side", "1,000 rows", WAYS[0]), ("The same, one after the other", "1,000 rows", WAYS[1]),
                                    ("A page of 20 rows while a request waits 2 s, side by side", "while one waits", WAYS[0]), ("That page while a request waits, one after the other", "while one waits", WAYS[1]))
      for place in row(name, *(f"{what}, {way}, {n} at once" for n in VISITORS), cells=3, path=FAST)],
    *[place for t, name in zip(LABELS, ("Recursion", "Whole numbers", "200 long pages", "SQLite")) for place in row(name, f"ms: {t} with labels", f"ms: {t} without labels")],
    *[(PAPER, r"^\| " + name + r" \|" + r"[^|\n]*\|" * 4 + " " + N + r" \|$", f"times as long with labels: {t}") for t, name in (("fib", "Recursion"), ("collatz", "Whole numbers"))],
    (PAPER, rf"A page with a query takes {N} ms", "ms: Doom /people/city7"),
    *[place for t, name in (("hello", "Start and print"), ("fib", "7 million calls"), ("collatz", "Arithmetic in loops, 11 million steps"), ("page", "200 pages of 1,000 lines"), ("data", "20,000 SQL statements"))
      for place in row(name, f"ms: {t} in Python", f"ms: {t} in Doom", path="docs/performance.md")],
]

# These need a person: a sentence around them says something about them, or they were measured.
BY_HAND = [
    ("docs/security.md", r"the (\d+) tests of the reference"),
    ("docs/paper.md", r"on the Rust one, (\d+ of \d+), and the reverse, (?:\d+ of \d+)"),
    ("docs/paper.md", r"Version (\d+\.\d+\.\d+)"),
    ("docs/beginners-guide.md", r"Version (\d+\.\d+\.\d+)"),
    ("README.md", r"Doom (\d+\.\d+) is an early preview"),
    ("site/footer.html", r"Doom (\d+\.\d+) is an early preview"),
    ("docs/compare/README.md", r"Doom (\d+\.\d+\.\d+), GCC"),
    ("docs/agents.md", r"in less than ([\d,]+) words"),
    ("docs/web.md", r"one script of less than (\d+ KB)"),
    ("docs/ui.md", r"The style has about (\d+ KB)"),
]

def keep_fuzz(logs, proved):
    """Adds what conformance/fuzz.py said to what is known about this version."""
    all_ = kept(); f = all_.get("fuzz", {})
    if f.get("version") != VERSION: f = {"version": VERSION, **{k: [0, 0] for k in ("artifacts", "sources", "reference", "secrets")}}
    for log in logs:
        text = open(log, encoding="utf-8", errors="replace").read()
        if "nothing broke a rule" not in text: sys.exit(f"{log}: something broke a rule, or it is not finished")
        for name, hours, said in {m[0]: m for m in re.findall(r"^(\w+): ([\d.]+) of .*? processor hours, (\{.*\})", text, re.M)}.values():
            f[name] = [round(f[name][0] + float(hours), 2), f[name][1] + json.loads(said)["tried"]]
        begin = re.search(r"starting from (\d+) programs, (\d+) in source code", text)
        f["from"] = [int(begin[1]), int(begin[2])]
    if proved: f["proved"] = proved
    all_["fuzz"] = f
    with open(MEASURED, "w", encoding="utf-8", newline="\n") as out: json.dump(all_, out, indent=1); out.write("\n")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--fuzz", nargs="+", metavar="LOG", default=[], help="what conformance/fuzz.py printed for this version")
    ap.add_argument("--proved", type=int, metavar="N", help="random programs beside the prover: DOOM_PROVE_ROUNDS=N cargo test --release -p doom-check nothing_that_is_proved")
    a = ap.parse_args()
    if a.fuzz or a.proved: keep_fuzz(a.fuzz, a.proved)
    def line(path, pattern):
        found = re.search(pattern, read(path), re.M)
        if not found: sys.exit(f"{path} has no text like {pattern}. Correct docs/numbers.py")
        return read(path).count("\n", 0, found.start(1)) + 1, found
    if a.list:
        for path, pattern, fact in PLACES:
            at, found = line(path, pattern)
            print(f"{path}:{at}: {found[1].replace('%2C', ',')}  {fact}")
        for path, pattern in BY_HAND:
            at, found = line(path, pattern)
            print(f"{path}:{at}: {found[1]}  by hand")
        return 0
    known, old, open_ = {name: FACTS[name]() for name in dict.fromkeys(p[2] for p in PLACES)}, 0, []
    for path, pattern, fact in PLACES:
        at, found = line(path, pattern)
        if known[fact] is None: open_.append(f"{path}:{at}: {fact}")
        # A guide keeps the number of the version before, and only the paper says that one is missing.
        if known[fact] is None and path != PAPER: continue
        new = known[fact] or OPEN
        if "%2C" in found[1]: new = new.replace(",", "%2C")
        if new == found[1]: continue
        old += 1
        print(f"{path}:{at}: {found[1]} -> {new}  {fact}")
        if not a.check:
            whole = read(path)
            with open(os.path.join(ROOT, path), "w", encoding="utf-8", newline="") as f: f.write(whole[:found.start(1)] + new + whole[found.end(1):])
    print("nothing is old" if not old else "docs/assets/draw.py draws the pictures again, and docs/print/print.py the PDFs" if not a.check else f"{old} old")
    if open_: print(f"{len(open_)} places wait for a measurement of version {VERSION}:\n  " + "\n  ".join(open_))
    return 1 if a.check and old else 0

if __name__ == "__main__":
    sys.exit(main())
