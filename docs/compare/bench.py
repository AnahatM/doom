#!/usr/bin/env python3
"""The same tasks in seven languages: builds them, checks that all answers agree, and measures.

    cargo build --release
    python3 docs/compare/bench.py                    # every language whose compiler is on the path
    python3 docs/compare/bench.py --only doom,python --runs 7
    python3 docs/compare/bench.py --web              # the small site in web/ instead

Each number is the median time of a whole process, start-up included. The programs run one after the
other in random order, so close other work first. A language without a compiler here is left out and named.
"""
import argparse, glob, http.client, os, platform, random, shutil, socket, statistics, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SPEED = os.path.join(HERE, "speed")
WINDOWS = os.name == "nt"
EXE = ".exe" if WINDOWS else ""
LIBRARY = "sqlite3.dll" if WINDOWS else "libsqlite3.dylib" if sys.platform == "darwin" else "libsqlite3.so"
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
    if "Java" in wanted and has("javac") and library:
        sh("javac", "-d", out("java"), *(os.path.join(SPEED, t.capitalize() + ".java") for t in TASKS))
        options = ["--enable-native-access=ALL-UNNAMED", "-Dsqlite=" + out(LIBRARY), "-cp", out("java")]
        made["Java"] = {t: ["java", *options, t.capitalize()] for t in TASKS}
    if "Python" in wanted:
        made["Python"] = {t: [sys.executable, os.path.join(SPEED, t + ".py")] for t in TASKS}
    doom = os.path.join(ROOT, "target", "release", "doom" + EXE)
    if "Doom" in wanted:
        if not os.path.exists(doom): sys.exit("build Doom first: cargo build --release")
        for t in TASKS: sh(doom, "build", os.path.join(SPEED, t + ".doom"), "-o", out(t + ".doomed"))
        made["Doom"] = {t: [doom, "run", out(t + ".doomed"), "--fuel", "5000000000"] for t in TASKS}
    return made

def sites(work, wanted):
    """The small site in every language that has one: {language: (command, port)}."""
    out = lambda *names: os.path.join(work, *names)
    web, made, sqlite = os.path.join(HERE, "web"), {}, sqlite_source()
    if shutil.which("gcc") and sqlite: sh("gcc", "-O2", "-fPIC", "-shared", os.path.join(sqlite, "sqlite3.c"), "-o", out(LIBRARY))
    library = os.path.exists(out(LIBRARY))
    if "C#" in wanted and shutil.which("dotnet") and library:
        shutil.copytree(os.path.join(SPEED, "csharp", "web"), out("cs"), ignore=shutil.ignore_patterns("obj", "bin"))
        sh("dotnet", "build", "-c", "Release", "--nologo", "-o", out("cs-out"), cwd=out("cs"))
        shutil.copy(out(LIBRARY), out("cs-out"))
        made["C#"] = [out("cs-out", "web" + EXE)], 18084
    if "Java" in wanted and shutil.which("javac") and library:
        sh("javac", "-d", out("java"), os.path.join(web, "Site.java"))
        made["Java"] = ["java", "--enable-native-access=ALL-UNNAMED", "-Dsqlite=" + out(LIBRARY), "-cp", out("java"), "Site"], 18083
    if "Python" in wanted: made["Python"] = [sys.executable, os.path.join(web, "site.py")], 18082
    if "Doom" in wanted:
        doom = os.path.join(ROOT, "target", "release", "doom" + EXE)
        sh(doom, "build", os.path.join(web, "site.doom"), "-o", out("site.doomed"))
        made["Doom"] = [doom, "run", out("site.doomed")], 18081
    return made

def visit(port, path):
    """Milliseconds for one request on a connection of its own."""
    start = time.perf_counter()
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.connect()
    # Without this thousands of closed connections would use up the ports.
    c.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, b"\x01\0\0\0" if WINDOWS else b"\x01\0\0\0\0\0\0\0")
    c.request("GET", path, headers={"Host": f"localhost:{port}"})
    answer = c.getresponse()
    answer.read()
    c.close()
    if answer.status != 200: sys.exit(f"port {port} answers {answer.status} to {path}")
    return (time.perf_counter() - start) * 1000

def measure_sites(work, wanted, requests):
    quiet = {**os.environ, "Logging__LogLevel__Default": "None"}
    print(f"{'site':9}{'path':16}{'median ms':>10}{'99% under':>10}   ({requests} requests, one after the other)")
    for language, (command, port) in sites(work, wanted).items():
        server = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=quiet)
        try:
            for _ in range(200):
                try: socket.create_connection(("127.0.0.1", port), 1).close(); break
                except OSError: time.sleep(0.05)
            for path in ("/hello", "/people/city7"):
                for _ in range(requests // 2): visit(port, path)
                times = sorted(visit(port, path) for _ in range(requests))
                print(f"{language:9}{path:16}{times[len(times) // 2]:10.2f}{times[len(times) * 99 // 100]:10.2f}", flush=True)
        finally:
            server.kill(); server.wait()

def measure(command):
    """Milliseconds and output of one run."""
    start = time.perf_counter()
    done = subprocess.run(command, capture_output=True)
    took = (time.perf_counter() - start) * 1000
    if done.returncode: sys.exit(f"{command}: exit {done.returncode}\n{done.stderr.decode(errors='replace')[:1000]}")
    # The languages write line ends and the apostrophe in HTML differently.
    return took, done.stdout.replace(b"\r", b"").replace(b"&#39;", b"&#x27;")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=11, help="runs of each program [default: 11]")
    ap.add_argument("--only", help="languages, separated by commas")
    ap.add_argument("--web", action="store_true", help="measure the web servers instead")
    ap.add_argument("--requests", type=int, default=2000, help="requests to each page of --web [default: 2000]")
    a = ap.parse_args()
    wanted = [l for l in LANGUAGES if not a.only or l.lower() in a.only.lower().split(",")]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        if a.web: return measure_sites(work, wanted, a.requests)
        made = build(work, wanted)
        languages = [l for l in LANGUAGES if l in made]
        print(f"median ms of {a.runs} runs with start-up, {platform.system()} {platform.machine()}, {os.cpu_count()} threads")
        print(f"{'task':9}" + "".join(f"{l:>9}" for l in languages))
        for t in TASKS:
            times, answers = {l: [] for l in languages}, {measure(made[l][t])[1] for l in languages}
            if len(answers) != 1: sys.exit(f"{t}: the languages give different answers")
            for _ in range(a.runs):
                for l in random.sample(languages, len(languages)): times[l].append(measure(made[l][t])[0])
            print(f"{t:9}" + "".join(f"{statistics.median(times[l]):9.1f}" for l in languages), flush=True)
        if left := [l for l in wanted if l not in made]: print("not measured, because a compiler is missing:", ", ".join(left))

if __name__ == "__main__":
    main()
