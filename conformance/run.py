#!/usr/bin/env python3
"""Conformance runner. Works against any `doom` command line.

    python3 conformance/run.py --doom "python3 reference/doom.py"
    python3 conformance/run.py --doom ./target/release/doom --check-codes

Each case builds a source file and, unless the build must be refused, runs the
sealed artifact. Exit codes: 0 ok, 1 build refused, 2 judge failed, 3 doomed.
With --check-codes, stderr must also contain the diagnostic code from SPEC.md.
--cases conformance/strict.json runs the cases for rules the Python reference predates.
--typed applies typed.json: the annotations and the build errors that static types bring.
A case with "files" is a package: "at" in its expectation is where the code must be reported.
A case with "steps" runs these commands in order in one directory that holds its files. Other steps change
files: "write" gives their texts, "replace" is [file, old, new], "copy" is [from, to] and "sql" is [database, statement...].
"in" is the directory of a command. With "visits" the command "start" then runs a server, and $PORT also
stands in the files and steps. "record" is the file in which "audit" events of a deployed program must be.
A case with "serve" gets a server that gives these answers in order. $PORT stands for its port, and
"requests" in its expectation is exactly what the server must have received.
A case with "visits" is a server. It gets these requests in order, one connection for each, and must
answer with the status, the body and the header lines they state, and without those under "absent".
A visit may wait some seconds first ("after") and keep the value of a cookie that the server sets:
"keep": {"ANN": "name"} puts it in the place of $ANN in later requests. "at_once" sends a request for
each of its values, which stand for $EACH, and ends them at the same time; the answers must have exactly
the statuses in "status".
A case with "database" finds a database that these SQL statements made, as if by another program.
"binary" holds files of a case that are no text: their bytes in hex, or how many zeros they have. A visit with
"hex" compares the bytes of the answer with these.
"audit" in an expectation lists events that must be on record, for which the case passes --audit.
"""
import argparse, contextlib, itertools, json, os, random, shlex, shutil, socket, sqlite3, subprocess, sys, tempfile, threading, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))

def load_cases(path, typed=False):
    cases = json.load(open(path, encoding="utf-8"))["cases"]
    if typed:
        changes = json.load(open(os.path.join(HERE, "typed.json"), encoding="utf-8"))["cases"]
        cases = [{**c, **changes.get(c["name"], {})} for c in cases]
    return cases

def run_steps(cmd, steps, d, env, check_codes):
    """Why the first step that did not do what it should failed, or None."""
    for n, s in enumerate(steps, 1):
        if "args" not in s:
            if why := change(s, d): return f"step {n}: {why}"
            continue
        r = subprocess.run(cmd + s["args"], capture_output=True, encoding="utf-8", env={**env, **s.get("env", {})}, cwd=os.path.join(d, s.get("in", ".")), timeout=120)
        where = f"step {n} ({' '.join(s['args'])})"
        if r.returncode != s["exit"]: return f"{where}: exit {r.returncode}, expected {s['exit']}: {r.stderr.strip()[:200]}"
        if "stdout" in s and r.stdout != s["stdout"]: return f"{where}: stdout {r.stdout!r}, expected {s['stdout']!r}"
        if check_codes and s.get("code", "") not in r.stderr: return f"{where}: stderr lacks diagnostic code {s['code']}"
        left = [f for f in s.get("absent", []) if os.path.exists(os.path.join(d, f))]
        if left: return f"{where}: {left[0]} was written"

def change(s, d):
    """Changes files between two commands, as an attacker or operator would. Returns why it could not."""
    at = lambda name: os.path.join(d, name)
    for name, text in s.get("write", {}).items(): put(d, name, text)
    if "replace" in s:
        name, old, new = s["replace"]
        text = open(at(name), encoding="utf-8").read()
        if old not in text: return f"{old!r} is not in {name}"
        with open(at(name), "w", encoding="utf-8", newline="") as fh: fh.write(text.replace(old, new))
    if "copy" in s: shutil.copyfile(*map(at, s["copy"]))
    if "sql" in s:
        with contextlib.closing(sqlite3.connect(at(s["sql"][0]))) as db:
            for sql in s["sql"][1:]: db.execute(sql)
            db.commit()

def put(d, name, text):
    os.makedirs(os.path.dirname(os.path.join(d, name)), exist_ok=True)
    with open(os.path.join(d, name), "w", encoding="utf-8") as fh: fh.write(text)

class Server:
    """Answers one request per connection and records what it received."""
    def __init__(self, answers):
        self.answers, self.requests = list(answers), []
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = str(self.listener.getsockname()[1])
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try: conn, _ = self.listener.accept()
            except OSError: return
            with conn:
                conn.settimeout(10)
                data = b""
                try:
                    while b"\r\n\r\n" not in data: data += conn.recv(65536) or b"\r\n\r\n"
                    head, _, body = data.partition(b"\r\n\r\n")
                    length = next((int(l.split(b":")[1]) for l in head.split(b"\r\n") if l.lower().startswith(b"content-length:")), 0)
                    while len(body) < length:
                        more = conn.recv(65536)
                        if not more: break
                        body += more
                    self.requests.append((head + b"\r\n\r\n" + body).decode("utf-8", "replace").replace(self.port, "$PORT"))
                    conn.sendall((self.answers.pop(0) if self.answers else "HTTP/1.1 500 No answer left\r\n\r\n").encode("utf-8"))
                except OSError: pass

    def close(self): self.listener.close()

def connect(port): return socket.create_connection(("127.0.0.1", port), timeout=15)

def answer(s, how="utf-8"):
    data = b""
    try:
        while more := s.recv(65536): data += more
    except ConnectionError: pass
    return data.decode(how, "replace")

def send(port, raw, how="utf-8"):
    """The whole answer to one request, or "" if there is none."""
    with connect(port) as s:
        s.sendall(raw.encode("utf-8", "surrogateescape"))
        return answer(s, how)

def send_at_once(port, raws):
    """The answers to requests that end at the same time, however slow this computer is."""
    open_ones = [connect(port) for _ in raws]
    try:
        for part in (slice(None, -1), slice(-1, None)):
            for s, raw in zip(open_ones, raws): s.sendall(raw.encode("utf-8", "surrogateescape")[part])
        with ThreadPoolExecutor(len(raws)) as pool: return list(pool.map(answer, open_ones))
    finally:
        for s in open_ones: s.close()

# Below the ports that systems give to outgoing connections, and each only once.
PORTS = itertools.cycle(range(20000, 32000))
for _ in range(random.randrange(12000)): next(PORTS)

def visit(command, c, d, env):
    """The same as visit_on, on a port that no other program took in the meantime."""
    for _ in range(5):
        result = visit_on(next(PORTS), command, c, d, env)
        if "could not listen on this address and port" not in (result[0] or ""): break
    return result

def visit_on(port, command, c, d, env):
    """Runs a server, sends the requests, stops it. Returns (why it failed or None, stdout, stderr)."""
    c = json.loads(json.dumps(c).replace("$PORT", str(port)))
    if "steps" in c:
        for name, text in c["files"].items(): put(d, name, text)
        if why := run_steps(command("", c), c["steps"], d, env, True): return why, "", ""
    else:
        built = subprocess.run(command("build", c), capture_output=True, encoding="utf-8", env=env, cwd=d)
        if built.returncode != 0: return f"build failed unexpectedly: {built.stderr.strip()[:300]}", "", ""
    out, err = open(os.path.join(d, "out"), "w+b"), open(os.path.join(d, "err"), "w+b")
    server = subprocess.Popen(command("run", c), stdout=out, stderr=err, env=env, cwd=os.path.join(d, c.get("start", {}).get("in", ".")))
    def read(f): return open(f.name, encoding="utf-8").read()
    why = None
    try:
        until = time.monotonic() + 30
        while "serving http" not in read(err):
            if server.poll() is not None or time.monotonic() > until: return f"the server did not start: {read(err)[:300]}", read(out), read(err)
            time.sleep(0.02)
        kept = {}
        for n, v in enumerate(c["visits"], 1):
            time.sleep(v.get("after", 0))
            raw = v["send"]
            for name, value in kept.items(): raw = raw.replace("$" + name, value)
            if "at_once" in v:
                answers = send_at_once(port, [raw.replace("$EACH", each) for each in v["at_once"]])
                found = {a.split(" ")[1] if a else "none" for a in answers}
                if found != {str(s) for s in v["status"]}: why = f"visit {n}: status {sorted(found)}, expected {v['status']}"; break
                continue
            head, _, body = send(port, raw, "latin-1" if "hex" in v else "utf-8").partition("\r\n\r\n")
            status = head.split(" ")[1] if head else "none"
            for name, cookie in v.get("keep", {}).items():
                kept[name] = next((l.split("=", 1)[1].split(";")[0] for l in head.split("\r\n") if l.startswith(f"Set-Cookie: {cookie}=")), "none")
            if status != str(v["status"]): why = f"status {status}, expected {v['status']}"
            elif found := [h for h in v.get("absent", []) if h in head]: why = f"unexpected header {found[0]!r}"
            elif "body" in v and body != v["body"]: why = f"body {body!r}, expected {v['body']!r}"
            elif "hex" in v and body.encode("latin-1").hex() != v["hex"]: why = f"body {body[:80]!r}, expected {v['hex'][:80]} in hex"
            elif "headers" in v and (missing := [h for h in v["headers"] if h not in head.split("\r\n")]): why = f"no header {missing[0]!r}"
            if why: why = f"visit {n}: {why}; {read(err)[-300:]}"; break
    finally:
        server.kill(); server.wait(); out.close(); err.close()
    return why or unrecorded(c, events_in(c, d, read(err))), read(out), read(err)

def events_in(c, d, err):
    """The record of effects: what stands in the log of a deployed program, without the times, or else in stderr."""
    if "record" not in c["expect"]: return err
    lines = open(os.path.join(d, c["expect"]["record"]), encoding="utf-8").read().splitlines()
    return "\n".join(line.partition(" ")[2] if line.split(" ")[0].isdigit() else line for line in lines)

def unrecorded(c, err):
    """The first audit event the case wants that is not there, or None."""
    events = [json.loads(line[6:]) for line in err.splitlines() if line.startswith("audit ")]
    missing = [e for e in c["expect"].get("audit", []) if e not in events]
    return f"no audit event {missing[0]!r} in {events!r}" if missing else None

def logged(err):
    """The records that log() wrote, without their times. Any other line stands for itself."""
    records = []
    for line in err.split("\n")[:-1]:
        try:
            record = json.loads(line.removeprefix("log "))
            if type(record.pop("time")) is not int or not line.startswith("log "): record = line
        except (ValueError, KeyError, AttributeError): record = line
        records.append(record)
    return records

def run_case(cmd, c, check_codes):
    """Why the case failed, or None."""
    if "serve" not in c: return run_alone(cmd, c, check_codes)
    server = Server(c["serve"])
    try:
        why = run_alone(cmd, json.loads(json.dumps({k: v for k, v in c.items() if k != "expect"}).replace("$PORT", server.port)) | {"expect": c["expect"]}, check_codes)
    finally: server.close()
    wanted = c["expect"].get("requests", [])
    if not why and server.requests != wanted: why = f"the server received {server.requests!r}, expected {wanted!r}"
    return why

def run_alone(cmd, c, check_codes):
    """Why the case failed, or None."""
    with tempfile.TemporaryDirectory() as d:
        shutil.copytree(os.path.join(HERE, "fixture", "data"), os.path.join(d, "data"))
        try: os.symlink("/etc/passwd", os.path.join(d, "data", "link"))
        except OSError: pass
        files = c.get("files") or {"case.doom": c["source"]}
        for name, text in files.items():
            put(d, name, text)
        for name, held in c.get("binary", {}).items():
            os.makedirs(os.path.dirname(os.path.join(d, name)), exist_ok=True)
            with open(os.path.join(d, name), "wb") as fh: fh.write(bytes(held) if isinstance(held, int) else bytes.fromhex(held))
        # A package is built by its Doomfile; otherwise the first file is the program.
        src = [] if "Doomfile" in files else [os.path.join(d, next(iter(files)))]
        art = os.path.join(d, "case.doomed")
        env = {k: v for k, v in os.environ.items() if not k.startswith("DOOM_")}
        for k, v in c.get("secrets", {}).items(): env["DOOM_SECRET_" + k] = v
        if "steps" in c and "visits" not in c:
            why = run_steps(cmd, c["steps"], d, env, check_codes)
            return why or ("expect" in c and unrecorded(c, events_in(c, d, ""))) or None
        if "database" in c:
            made = os.path.join(d, "case.db")
            with contextlib.closing(sqlite3.connect(made)) as db:
                for sql in c["database"]: db.execute(sql)
                db.commit()
            c = {**c, "args": [*c.get("args", []), "--db", made]}
        if "visits" in c:
            def command(what, c):
                if "steps" in c: return cmd + (c["start"]["args"] if what else [])
                for name, text in (c.get("files") or {"case.doom": c["source"]}).items():
                    with open(os.path.join(d, name), "w", encoding="utf-8") as fh: fh.write(text)
                if what == "build": return cmd + ["build", *src, "-o", art]
                return cmd + ["run", art, "--root", d, *c.get("args", []), *(x for k, v in c["inputs"].items() for x in ("--input", f"{k}={v}"))]
            why, out, err = visit(command, c, d, env)
            if not why and out != c["expect"].get("stdout", ""): why = f"stdout {out!r}, expected {c['expect'].get('stdout', '')!r}"
            if not why and check_codes and c["expect"].get("code", "") not in err: why = f"stderr lacks diagnostic code {c['expect']['code']}"
            return why
        b = subprocess.run(cmd + ["build", *src, "-o", art], capture_output=True, encoding="utf-8", env=env, cwd=d)
        exp = c["expect"]; why = None; err = b.stderr
        if exp.get("build") == "refused":
            if b.returncode != 1: why = f"build exit {b.returncode}, expected 1 (refused)"
            elif os.path.exists(art): why = "an artifact was written for a refused build"
        elif b.returncode != 0:
            why = f"build failed unexpectedly: {b.stderr.strip()[:200]}"
        else:
            args = ["run", art, "--root", d, *c.get("args", [])]
            for k, v in c["inputs"].items(): args += ["--input", f"{k}={v}"]
            r = subprocess.run(cmd + args, capture_output=True, encoding="utf-8", env=env, cwd=d, timeout=120)
            err = r.stderr
            if r.returncode != exp["exit"]: why = f"run exit {r.returncode}, expected {exp['exit']}: {r.stderr.strip()[:200]}"
            elif r.stdout != exp["stdout"]: why = f"stdout {r.stdout!r}, expected {exp['stdout']!r}"
            elif "log" in exp and logged(r.stderr) != exp["log"]: why = f"log {logged(r.stderr)!r}, expected {exp['log']!r}"
            else: why = unrecorded(c, err)
        if not why and check_codes and "code" in exp and exp["code"] not in err:
            why = f"stderr lacks diagnostic code {exp['code']}"
        if not why and check_codes and "at" in exp:
            place = exp["at"]
            if not any(place in line and exp["code"] in line for line in err.splitlines()):
                why = f"stderr does not report {exp['code']} at {place}"
        return why

def report(c, why):
    print(f"{'FAIL' if why else 'PASS'}  [{c['group']}] {c['name']}" + (f"  -- {why}" if why else ""))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--doom", required=True, help="command that invokes the doom CLI")
    ap.add_argument("--check-codes", action="store_true")
    ap.add_argument("--only", help="run only cases whose name contains this text")
    ap.add_argument("--cases", default=os.path.join(HERE, "cases.json"),
                    help="case file (default: cases.json next to this script)")
    ap.add_argument("--jobs", type=int, default=min(8, os.cpu_count() or 1), help="cases to run at once")
    ap.add_argument("--typed", action="store_true", help="for an implementation with static types")
    a = ap.parse_args()
    cmd = shlex.split(a.doom)
    cmd[-1:] = [os.path.abspath(cmd[-1])] if os.path.exists(cmd[-1]) else cmd[-1:]
    cases = [c for c in load_cases(a.cases, a.typed) if not a.only or a.only in c["name"]]
    failed = 0
    # Each case has a directory and processes of its own, so several can run at once.
    with ThreadPoolExecutor(a.jobs) as pool:
        for c, why in zip(cases, pool.map(lambda c: run_case(cmd, c, a.check_codes), cases)):
            failed += bool(why); report(c, why)
    print(f"\n{len(cases) - failed}/{len(cases)} passed")
    return 1 if failed else 0

if __name__ == "__main__":
    sys.exit(main())
