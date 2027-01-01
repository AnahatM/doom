#!/usr/bin/env python3
"""The same tasks in seven languages: builds them, checks that all answers agree, and measures.

    cargo build --release
    python3 docs/compare/bench.py                    # every language whose compiler is on the path
    python3 docs/compare/bench.py --only doom,python --runs 7
    python3 docs/compare/bench.py --web              # the small site in web/ instead

Each number is the processor time of a whole process with all its threads, start-up included: the median of many rounds, in
which the programs take turns. turns.py says how that stands other work on the same computer. Web servers need the clock, so
there the best third of the rounds counts. A language without a compiler here is left out and named.
"""
import argparse, contextlib, glob, importlib.util, json, multiprocessing, os, platform, random, re, shutil, signal, socket, statistics, struct, subprocess, sys, tempfile, threading, time
from turns import best_third, in_turns, measure, stay_on_fast_cores

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SPEED = os.path.join(HERE, "speed")
WINDOWS = os.name == "nt"
EXE = ".exe" if WINDOWS else ""
DOOM = os.path.join(ROOT, "target", "release", "doom" + EXE)
LIBRARY = "sqlite3.dll" if WINDOWS else "libsqlite3.dylib" if sys.platform == "darwin" else "libsqlite3.so"
PATIENCE = 5    # seconds that a visitor waits for an answer
TASKS = ("hello", "fib", "collatz", "page", "data")
LANGUAGES = ("C", "C++", "Rust", "C#", "Java", "Python", "Doom")

def sh(*command, cwd=None):
    done = subprocess.run([str(c) for c in command], cwd=cwd, capture_output=True, text=True, errors="replace")
    if done.returncode: sys.exit(f"{' '.join(map(str, command))}\n{done.stdout[-2000:]}{done.stderr[-2000:]}")

def sqlite_source():
    """The copy of SQLite that Doom is built with, so that every language uses the same one."""
    home = os.environ.get("CARGO_HOME", os.path.join(os.path.expanduser("~"), ".cargo"))
    found = sorted(glob.glob(os.path.join(home, "registry", "src", "*", "libsqlite3-sys-*", "sqlite3", "sqlite3.c")))
    return os.path.dirname(found[-1]) if found else None

def java():
    """The newest JDK on this computer, whether it is on the path or not: the folder with its programs, or None."""
    places = (r"C:\Program Files\Java\*", r"C:\Program Files\Eclipse Adoptium\*", "/usr/lib/jvm/*", "/Library/Java/JavaVirtualMachines/*/Contents/Home")
    homes = [os.environ.get("JAVA_HOME", ""), os.path.dirname(os.path.dirname(shutil.which("javac") or ""))] + [h for p in places for h in glob.glob(p)]
    def version(home):
        try: found = re.search(r'^JAVA_VERSION="(\d+)', open(os.path.join(home, "release"), encoding="utf-8").read(), re.M)
        except OSError: return 0
        return int(found[1]) if found and os.path.exists(os.path.join(home, "bin", "javac" + EXE)) else 0
    best = max(homes, key=version)
    # The programs call SQLite in a way that Java has since version 22.
    return os.path.join(best, "bin") if version(best) >= 22 else None

def build(work, wanted):
    """Builds every program and returns {language: {task: command}}."""
    out = lambda *names: os.path.join(work, *names)
    has = lambda tool: shutil.which(tool)
    made, sqlite = {}, sqlite_source()
    if has("gcc") and sqlite:
        sh("gcc", "-O2", "-c", os.path.join(sqlite, "sqlite3.c"), "-fPIC", "-o", out("sqlite3.o"))
        sh("gcc", "-shared", out("sqlite3.o"), "-o", out(LIBRARY))
    library = os.path.exists(out(LIBRARY))
    for language, compiler, ending in (("C", "gcc", "c"), ("C++", "g++", "cpp")):
        if language in wanted and has(compiler) and library:
            made[language] = {}
            for t in TASKS:
                needs = [out("sqlite3.o"), "-I" + sqlite] if t == "data" else []
                sh(compiler, "-O2", os.path.join(SPEED, f"{t}.{ending}"), *needs, "-o", out(f"{ending}_{t}{EXE}"), *([] if WINDOWS else ["-lm", "-lpthread", "-ldl"]))
                made[language][t] = [out(f"{ending}_{t}{EXE}")]
    if "Rust" in wanted and has("cargo"):
        shutil.copytree(os.path.join(SPEED, "rust"), out("rust"))
        sh("cargo", "build", "--release", "--quiet", "--target-dir", out("rust-target"), cwd=out("rust"))
        made["Rust"] = {t: [out("rust-target", "release", t + EXE)] for t in TASKS}
    if "C#" in wanted and has("dotnet") and library:
        made["C#"] = {}
        for t in TASKS:
            shutil.copytree(os.path.join(SPEED, "csharp", t), out("cs", t), ignore=shutil.ignore_patterns("obj", "bin"))
            sh("dotnet", "build", "-c", "Release", "--nologo", "-o", out("cs-out", t), cwd=out("cs", t))
            shutil.copy(out(LIBRARY), out("cs-out", t))
            made["C#"][t] = [out("cs-out", t, t + EXE)]
    if "Java" in wanted and (jdk := java()) and library:
        sh(os.path.join(jdk, "javac"), "-d", out("java"), *(os.path.join(SPEED, t.capitalize() + ".java") for t in TASKS))
        options = ["--enable-native-access=ALL-UNNAMED", "-Dsqlite=" + out(LIBRARY), "-cp", out("java")]
        made["Java"] = {t: [os.path.join(jdk, "java" + EXE), *options, t.capitalize()] for t in TASKS}
    if "Python" in wanted:
        made["Python"] = {t: [sys.executable, os.path.join(SPEED, t + ".py")] for t in TASKS}
    doom = DOOM
    if "Doom" in wanted:
        if not os.path.exists(doom): sys.exit("build Doom first: cargo build --release")
        for t in TASKS: sh(doom, "build", os.path.join(SPEED, t + ".doom"), "-o", out(t + ".doomed"))
        made["Doom"] = {t: [doom, "run", out(t + ".doomed"), "--fuel", "5000000000"] for t in TASKS}
    return made

def sites(work, wanted):
    """The small site in every language that has one: {language: (command, port)}. All keep the same rows in a file with a
    write-ahead log, ask the same question, and give the same page."""
    out = lambda *names: os.path.join(work, *names)
    web, made, sqlite = os.path.join(HERE, "web"), {}, sqlite_source()
    if shutil.which("gcc") and sqlite: sh("gcc", "-O2", "-fPIC", "-shared", os.path.join(sqlite, "sqlite3.c"), "-o", out(LIBRARY))
    library = os.path.exists(out(LIBRARY))
    if "C#" in wanted and shutil.which("dotnet") and library:
        shutil.copytree(os.path.join(SPEED, "csharp", "web"), out("cs"), ignore=shutil.ignore_patterns("obj", "bin"))
        sh("dotnet", "build", "-c", "Release", "--nologo", "-o", out("cs-out"), cwd=out("cs"))
        shutil.copy(out(LIBRARY), out("cs-out"))
        made["C#"] = [out("cs-out", "web" + EXE), out("site-cs.db")], 18084
    if "Java" in wanted and (jdk := java()) and library:
        sh(os.path.join(jdk, "javac"), "-d", out("java"), os.path.join(web, "Site.java"))
        made["Java"] = [os.path.join(jdk, "java" + EXE), "--enable-native-access=ALL-UNNAMED", "-Dsqlite=" + out(LIBRARY), "-cp", out("java"), "Site", out("site-java.db")], 18083
    if "Python" in wanted:
        made["Python alone"] = [sys.executable, os.path.join(web, "site.py"), out("site-alone.db")], 18082
        if all(map(importlib.util.find_spec, ("uvicorn", "starlette"))): made["Python"] = [sys.executable, os.path.join(web, "served.py"), out("site-served.db")], 18088
        else: print("without the usual server of Python: pip install uvicorn[standard] starlette")
    if "Doom" in wanted:
        doom = DOOM
        sh(doom, "build", os.path.join(web, "site.doom"), "-o", out("site.doomed"))
        made["Doom"] = [doom, "run", out("site.doomed"), "--db", out("site.db")], 18081
    return made

def body(port, path):
    """The page itself, with the same letter for every id."""
    with socket.create_connection(("127.0.0.1", port)) as c:
        c.sendall(f"GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n".encode())
        whole = b"".join(iter(lambda: c.recv(65536), b""))
    return re.sub(rb"[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}", b"i" * 36, whole.partition(b"\r\n\r\n")[2])

def visit(port, path):
    """Milliseconds for one request on a connection of its own."""
    start = time.perf_counter()
    with socket.create_connection(("127.0.0.1", port)) as c:
        # The limit of the system, because with that of Python the ticks of the clock would be measured on Windows. On that
        # system a server with several processes sometimes takes a connection that none of them ever reads.
        c.setsockopt(socket.SOL_SOCKET, socket.SO_RCVTIMEO, PATIENCE * 1000 if WINDOWS else struct.pack("ll", PATIENCE, 0))
        # Without this thousands of closed connections would use up the ports.
        c.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, b"\x01\0\0\0" if WINDOWS else b"\x01\0\0\0\0\0\0\0")
        c.sendall(f"GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n".encode())
        status = c.recv(65536)[9:12]
        while c.recv(65536): pass
    if not status: raise ConnectionError("the server closed the connection")
    if status != b"200": sys.exit(f"port {port} answers {status} to {path}")
    return (time.perf_counter() - start) * 1000

def visit_until(port, path, until):
    """How many answers one visitor gets, one after the other. A server that is full closes a connection, and one that
    forgets a connection loses the time that the visitor waits."""
    done = 0
    while time.time() < until:
        with contextlib.suppress(ConnectionError, TimeoutError, BlockingIOError): visit(port, path); done += 1
    return done

def patient_visit(port, path):
    """The same for one visitor alone, who tries again."""
    while True:
        with contextlib.suppress(ConnectionError, TimeoutError, BlockingIOError): return visit(port, path)

def each_second(pool, visitors, port, path, seconds):
    """Requests per second for so many visitors at once. Each is a process, or else they would wait for each other."""
    until = time.time() + seconds
    return sum(pool.starmap(visit_until, [(port, path, until)] * visitors, chunksize=1)) / seconds

@contextlib.contextmanager
def started(command, port):
    quiet = {**os.environ, "Logging__LogLevel__Default": "None"}
    server = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=quiet, start_new_session=not WINDOWS)
    try:
        while True:
            if server.poll() is not None: sys.exit(f"{' '.join(command)}: ended with exit {server.returncode} instead of serving")
            try: socket.create_connection(("127.0.0.1", port), 1).close(); break
            except OSError: time.sleep(0.05)
        yield
    finally:
        # With the processes that it has started itself.
        if WINDOWS: subprocess.run(["taskkill", "/T", "/F", "/PID", str(server.pid)], capture_output=True)
        else: os.killpg(server.pid, signal.SIGKILL)
        server.wait()

def one_visitor(made, requests, rounds):
    """{"Doom /hello": ms}: the servers take turns, and in each round every page is asked for this often."""
    pages = [(language, path) for language in made for path in ("/hello", "/people/city7")]
    found = {page: [] for page in pages}
    with contextlib.ExitStack() as servers:
        for command, port in made.values(): servers.enter_context(started(command, port))
        for path in ("/hello", "/people/city7"):
            if len({body(port, path) for _, port in made.values()}) != 1: sys.exit(f"{path}: the languages give different pages")
        for language, path in pages:
            for _ in range(requests): patient_visit(made[language][1], path)
        for _ in range(rounds):
            for language, path in random.sample(pages, len(pages)):
                found[language, path].append(statistics.median(patient_visit(made[language][1], path) for _ in range(requests)))
    return {f"{language} {path}": best_third(times) for (language, path), times in found.items()}

def many_visitors(rows, pool, visitors, rounds, seconds):
    """{row: [requests per second for each number of visitors]}. A row is a port, a path, and what else happens meanwhile."""
    turns = [(name, n) for name in rows for n in visitors]
    found = {turn: [] for turn in turns}
    for port, path, _ in rows.values(): each_second(pool, 1, port, path, 0.5)
    for _ in range(rounds):
        for name, n in random.sample(turns, len(turns)):
            port, path, meanwhile = rows[name]
            with meanwhile(): found[name, n].append(each_second(pool, n, port, path, seconds))
    return {name: [best_third(found[name, n], most=True) for n in visitors] for name in rows}

@contextlib.contextmanager
def slow_server():
    """Another server, which takes two seconds for each answer."""
    slow = socket.create_server(("127.0.0.1", 18087))
    def answer(conn):
        with conn:
            conn.recv(65536); time.sleep(2)
            conn.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
    def serve():
        with contextlib.suppress(OSError):
            while True: threading.Thread(target=answer, args=(slow.accept()[0],), daemon=True).start()
    threading.Thread(target=serve, daemon=True).start()
    try: yield
    finally: slow.close()

def waiting(port, seconds):
    """Meanwhile, one visitor asks again and again for the page that waits for the slow server."""
    @contextlib.contextmanager
    def meanwhile():
        busy = threading.Thread(target=visit_until, args=(port, "/wait", time.time() + seconds + 1), daemon=True)
        busy.start(); time.sleep(0.5)
        try: yield
        finally: busy.join()
    return meanwhile

@contextlib.contextmanager
def both_ways(work, seconds):
    """Two servers with pages that take longer: one that answers side by side, and one that does not. Gives their rows."""
    out, rows = lambda name: os.path.join(work, name), {}
    with open(os.path.join(HERE, "web", "wait.doom"), encoding="utf-8") as f: source = f.read()
    with contextlib.ExitStack() as servers:
        servers.enter_context(slow_server())
        for says, port, options in (("side by side", 18086, []), ("one after the other", 18085, ["--workers", "1"])):
            with open(out(f"wait{port}.doom"), "w", encoding="utf-8") as f: f.write(source.replace("18086", str(port)))
            sh(DOOM, "build", out(f"wait{port}.doom"), "-o", out(f"wait{port}.doomed"))
            servers.enter_context(started([DOOM, "run", out(f"wait{port}.doomed"), "--db", out(f"wait{port}.db"), *options], port))
            rows[f"Doom, 1,000 rows, {says}"] = port, "/all", contextlib.nullcontext
            rows[f"Doom, while one waits, {says}"] = port, "/people/city7", waiting(port, seconds)
        yield rows

def measure_sites(work, wanted, a):
    visitors, out = [int(n) for n in a.visitors.split(",")], lambda name: os.path.join(work, name)
    # The visitors may run anywhere. Whatever is started after them stays on the fast cores.
    with multiprocessing.Pool(max(visitors)) as pool:
        # So that no process begins only when the time runs already.
        pool.map(time.sleep, [0.5] * max(visitors), chunksize=1)
        stay_on_fast_cores()
        made = sites(work, wanted)
        one = one_visitor(made, a.requests, a.rounds)
        print(f"ms for one request, one after the other. The middle of the best third of {a.rounds} rounds with {a.requests} requests each")
        for page, ms in one.items(): print(f"{page:26}{ms:8.2f}", flush=True)
        for path in glob.glob(out("site*.db*")): os.remove(path)
        print(f"\nrequests per second. The middle of the best third of {a.rounds} rounds of {a.seconds} s\n{'visitors at once':42}" + "".join(f"{n:>9}" for n in visitors))
        with contextlib.ExitStack() as servers:
            for command, port in made.values(): servers.enter_context(started(command, port))
            many = many_visitors({l: (port, "/people/city7", contextlib.nullcontext) for l, (_, port) in made.items()}, pool, visitors, a.rounds, a.seconds)
        if "Doom" in made:
            with both_ways(work, a.seconds) as rows: many |= many_visitors(rows, pool, visitors, a.rounds, a.seconds)
        for name, found in many.items(): print(f"{name:42}" + "".join(f"{n:9.1f}" for n in found), flush=True)
    return {"one": one, "many": many}

def answer(command):
    """What a program says. The languages write line ends and the apostrophe in HTML differently."""
    return measure(command)[1].replace(b"\r", b"").replace(b"&#39;", b"&#x27;")

def measure_tasks(work, wanted, a):
    made = build(work, wanted)
    stay_on_fast_cores()
    languages, found, hows = [l for l in LANGUAGES if l in made], {}, []
    print(f"processor time in ms with start-up, median of {a.runs} rounds, {platform.system()} {platform.machine()}, {os.cpu_count()} threads")
    print(f"{'task':9}" + "".join(f"{l:>9}" for l in languages))
    for t in TASKS:
        if len({answer(made[l][t]) for l in languages}) != 1: sys.exit(f"{t}: the languages give different answers")
        found[t], how = in_turns({l: made[l][t] for l in languages}, a.runs, a.limit)
        hows.append(how)
        print(f"{t:9}" + "".join(f"{found[t][l]['median']:9.1f}" for l in languages), flush=True)
    for title, what in (("smallest", "least"), ("spread %", "spread")):
        print(f"\n{title}")
        for t in TASKS: print(f"{t:9}" + "".join(f"{found[t][l][what]:9.1f}" for l in languages))
    print(f"\nThe spread is how far the middle half of the rounds lies apart. {told(hows, a.limit)}")
    if left := [l for l in wanted if l not in made]: print("not measured, because a compiler is missing:", ", ".join(left))
    return {"tasks": found, "how": hows}

def told(hows, limit):
    """What other programs did meanwhile."""
    others = [h["others"] for h in hows]
    return (f"Other programs kept {min(others)} to {max(others)}% of the processors busy. {sum(h['thrown'] for h in hows)} rounds with more than {limit}% "
            f"were thrown away, and {sum(h['above'] for h in hows)} of the {sum(h['rounds'] for h in hows)} that count had more too.")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=11, help="rounds that count for each task [default: 11]")
    ap.add_argument("--limit", type=int, default=50, help="how busy other programs may keep the processors in such a round, in %% [default: 50]")
    ap.add_argument("--only", help="languages, separated by commas")
    ap.add_argument("--web", action="store_true", help="measure the web servers instead")
    ap.add_argument("--rounds", type=int, default=15, help="rounds of --web [default: 15]")
    ap.add_argument("--requests", type=int, default=200, help="requests to each page in a round of --web [default: 200]")
    ap.add_argument("--visitors", default="1,4,16", help="visitors at once for --web [default: 1,4,16]")
    ap.add_argument("--seconds", type=int, default=2, help="how long each number of visitors comes in a round [default: 2]")
    ap.add_argument("--json", metavar="FILE", help="keep the numbers there too")
    ap.add_argument("--doom", help="another build of Doom to measure")
    a = ap.parse_args()
    global DOOM
    DOOM = a.doom or DOOM
    wanted = [l for l in LANGUAGES if not a.only or l.lower() in a.only.lower().split(",")]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        found = measure_sites(work, wanted, a) if a.web else measure_tasks(work, wanted, a)
    if a.json:
        with open(a.json, "w", encoding="utf-8") as f: json.dump(found, f)

if __name__ == "__main__":
    main()
