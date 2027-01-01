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
the statuses in "status", as often as "count" says if there is one, and those with status 200 the body in "body" if there is one.
A visit with "leave" sends its request and does not wait for the answer. One with "within" has to be answered
in so many seconds. One with "restart" sends nothing: it stops the server as a crash would, changes files as a
step does, and starts it again. With "fails" the server must end then, with this code.
A case with "database" finds a database that these SQL statements made, as if by another program.
"binary" holds files of a case that are no text: their bytes in hex, or how many zeros they have. A visit with
"hex" compares the bytes of the answer with these.
A case with "mail" gets a mail server of this kind (see mailbox_server.py), whose port is $MAIL and whose secrets are set. "mail" in its
expectation says what the server must have got: "mails" in order, what came in the "clear", and how many "connections".
A visit with "read" sends nothing: it waits for the mail with this number and keeps parts of it: "find": {"LINK": "https://\\S+"}. With
"find" beside "send" they are parts of the answer. "codes" makes codes of an app before a visit: {"CODE": ["KEY", 1]} is the one that
follows on the present one for the kept $KEY. "pages": {"PAGE": "LINK"} makes the
digest that the page of the kept link $LINK sends along. "same" says that the answer must be the one that is kept under this name, or keeps it.
$LENGTH in a request is the length of its body, and $VERSION the version of the doom that runs.
"like_log" is a pattern for the output of the server, and "never" lists texts that must not stand in the output of the server.
"matches" and "lacks" are patterns that the head and the body of an
answer must have, or must not have, where the runtime itself adds a text to a page.
"audit" in an expectation lists events that must be on record, for which the case passes --audit.
A server can have a second address for its operator, whose port is $PRIVATE. A visit with "private" goes there.
"like" is a pattern for the body. "run" is a command while the server runs, as in "steps", and "begin" one that is not waited for until the
end. "hear" waits for the answer to the first visit with "leave", and "ends" until the server has ended with this
code. $OUTSIDE is the port of "serve" for a case with visits, and an answer there can be a list of seconds to wait
and a text. "lines" in an expectation are for --log-format json: objects whose fields must be in one line each, and
every line has to be an object.
A case whose times this computer could not keep is repeated, and the last lines name all of these. Only a case
that waits on purpose ("after") or has to be fast ("within") can be repeated.
"""
import argparse, contextlib, functools, hashlib, itertools, json, os, random, re, shlex, shutil, socket, sqlite3, subprocess, sys, tempfile, threading, time
from concurrent.futures import ThreadPoolExecutor
from mailbox_server import Mailbox, code, PASSWORD, ROOT, USER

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
        if not re.search(s.get("like", ""), r.stdout): return f"{where}: stdout {r.stdout!r}, expected something like {s['like']!r}"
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
                    given = self.answers.pop(0) if self.answers else "HTTP/1.1 500 No answer left\r\n\r\n"
                    if isinstance(given, list): time.sleep(given[0]); given = given[1]
                    conn.sendall(given.encode("utf-8"))
                except OSError: pass

    def close(self): self.listener.close()

def connect(port): return socket.create_connection(("127.0.0.1", port), timeout=60)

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
class Ports:
    def __init__(self, ports):
        self.all = itertools.cycle(ports)
        for _ in range(random.randrange(len(ports))): next(self.all)
    def __next__(self):
        for _ in range(5000):
            port = next(self.all)
            # Windows keeps hundreds of ports in a row for itself, and others after each start.
            with socket.socket() as s:
                try: s.bind(("127.0.0.1", port))
                except OSError: continue
            return port
        raise OSError("no port is free")

PORTS = Ports(range(20000, 32000))

# Seconds that a request may take beyond the time that a case waits on purpose.
SLOW = 0.7
# Seconds that a server gets after the last answer to finish what the case expects of it. A job that is wrong stays wrong.
FINISH = 30
# Seconds that a job gets to end after the time for which a case waits. It begins on time, and a busy disk can need seconds to keep its changes.
JOB = 30

class TooSlow(Exception):
    """A case about times failed on a computer that was too busy to keep them, which says nothing about Doom."""

def with_ports(c, port, private): return json.loads(json.dumps(c).replace("$PORT", str(port)).replace("$PRIVATE", str(private)))

# What the server says if another program has one of its two ports.
TAKEN = ("could not listen on this address and port", "cannot listen for the operator")

def visit(cmd, command, c, d, env, box=None):
    """The same as visit_on, on a port that no other program took in the meantime."""
    for _ in range(5):
        result = visit_on(next(PORTS), cmd, command, c, d, env, box)
        if not any(taken in (result[0] or "") for taken in TAKEN): break
    return result

def measured(raw):
    """A request with its length, which is known only now, because a kept value is not as long as its name."""
    return raw.replace("$LENGTH", str(len(raw.partition("\r\n\r\n")[2].encode("utf-8", "surrogateescape"))))

def find(patterns, text, kept):
    """Keeps parts of a text by name. Returns why it could not."""
    for name, pattern in patterns.items():
        if not (found := re.search(pattern, text)): return f"nothing like {pattern!r} in {text[:300]!r}"
        kept[name] = found[1] if found.re.groups else found[0]

def job_within(c, seconds):
    """Whether a job of the case has to run in a wait of this length."""
    return any(int(every) < seconds for every in re.findall(r'every \\"(\d+)s\\"', json.dumps(c.get("files") or c.get("source", ""))))

def jobs(err):
    """How many jobs have begun on record, and how many of these go on."""
    started, ended = err.count('"event":"job.begun"'), err.count('"event":"job.ended"') + err.count('"event":"job.doomed"')
    return started, started - ended

def visit_on(port, cmd, command, c, d, env, box):
    """Runs a server, sends the requests, stops it. Returns (why it failed or None, stdout, stderr)."""
    private = next(PORTS)
    c = with_ports(c, port, private)
    if "steps" in c:
        for name, text in c["files"].items(): put(d, name, text)
        if why := run_steps(cmd, c["steps"], d, env, True): return why, "", ""
    else:
        built = subprocess.run(command("build", c), capture_output=True, encoding="utf-8", env=env, cwd=d)
        if built.returncode != 0: return f"build failed unexpectedly: {built.stderr.strip()[:300]}", "", ""
    # The record says when a job has ended.
    watched = "steps" not in c and any(job_within(c, v.get("after", 0)) for v in c["visits"])
    if watched and "--audit" not in c.get("args", []): c["args"] = [*c.get("args", []), "--audit"]
    out, err = open(os.path.join(d, "out"), "w+b"), open(os.path.join(d, "err"), "w+b")
    def read(f): return open(f.name, encoding="utf-8").read()
    def start():
        """The server, and whether it serves."""
        before = read(err).count("serving http")
        server = subprocess.Popen(command("run", c), stdout=out, stderr=err, env=env, cwd=os.path.join(d, c.get("start", {}).get("in", ".")))
        until = time.monotonic() + 30
        while read(err).count("serving http") == before:
            if server.poll() is not None or time.monotonic() > until: return server, False
            time.sleep(0.02)
        return server, True
    server, serves = start()
    why, left, begun, pool = None, [], [], ThreadPoolExecutor(4)
    try:
        if not serves: return f"the server did not start: {read(err)[:300]}", read(out), read(err)
        kept, slow, before = {}, False, time.monotonic()
        for n, v in enumerate(c["visits"], 1):
            # A session of two seconds ends for good if this computer needs three for a wait of one.
            slow |= "after" in v and time.monotonic() - before > SLOW
            before = time.monotonic()
            earlier, _ = jobs(read(err))
            time.sleep(v.get("after", 0))
            # The wait is for the job, whose changes nobody sees before it has ended. It does not count as a late computer.
            waited = time.monotonic()
            while watched and job_within(c, v.get("after", 0)) and server.poll() is None and time.monotonic() - waited < JOB:
                now, going = jobs(read(err))
                if now > earlier and not going: break
                time.sleep(0.05)
            before += time.monotonic() - waited
            if "restart" in v:
                server.kill(); server.wait()
                if why := change(v["restart"], d): why = f"visit {n}: {why}"; break
                before = len(read(err))
                server, serves = start()
                if "fails" in v["restart"]:
                    if serves or server.poll() is None or v["restart"]["fails"] not in read(err)[before:]: why = f"visit {n}: the server should end with {v['restart']['fails']}: {read(err)[before:][:300]}"
                    break
                if not serves: why = f"visit {n}: the server did not start again: {read(err)[before:][:300]}"; break
                continue
            for name, (key, step) in v.get("codes", {}).items(): kept[name] = code(kept[key], step)
            for name, link in v.get("pages", {}).items(): kept[name] = hashlib.sha256(f"page:{kept.get(link, link)}".encode()).hexdigest()
            if "read" in v:
                mail = box.wait(v["read"])
                why = find(v["find"], mail["body"], kept) if mail else f"mail {v['read']} did not come"
                if why: why = f"visit {n}: {why}; {read(err)[-300:]}"; break
                continue
            if "begin" in v:
                begun.append(pool.submit(run_steps, cmd, [v["begin"]], d, env, True))
                continue
            if "run" in v:
                if why := run_steps(cmd, [v["run"]], d, env, True): why = f"visit {n}: {why}"; break
                continue
            if "ends" in v:
                try: ended = server.wait(30)
                except subprocess.TimeoutExpired: ended = "none"
                if ended != v["ends"]: why = f"visit {n}: the server ended with {ended}, expected {v['ends']}: {read(err)[-300:]}"; break
                continue
            raw = v.get("send", "")
            for name, value in kept.items(): raw = raw.replace("$" + name, value)
            if "at_once" in v:
                answers = send_at_once(port, [measured(raw.replace("$EACH", each)) for each in v["at_once"]])
                found = {a.split(" ")[1] if a else "none" for a in answers}
                if found != {str(s) for s in v["status"]}: why = f"visit {n}: status {sorted(found)}, expected {v['status']}"; break
                if wrong := [s for s, n in v.get("count", {}).items() if sum(a.split(" ")[1:2] == [s] for a in answers) != n]: why = f"visit {n}: not {v['count'][wrong[0]]} answers with {wrong[0]}"; break
                bodies = {a.partition("\r\n\r\n")[2] for a in answers if a.split(" ")[1] == "200"}
                if "body" in v and bodies != {v["body"]}: why = f"visit {n}: bodies {sorted(bodies)[:5]}, expected {v['body']!r}"; break
                continue
            if v.get("leave"):
                left.append(connect(port)); left[-1].sendall(raw.encode("utf-8"))
                continue
            began = time.monotonic()
            if v.get("hear"): got = answer(left.pop(0))
            else: got = send(private if v.get("private") else port, measured(raw), "latin-1" if "hex" in v else "utf-8")
            head, _, body = got.partition("\r\n\r\n")
            status = head.split(" ")[1] if head else "none"
            for name, cookie in v.get("keep", {}).items():
                kept[name] = next((l.split("=", 1)[1].split(";")[0] for l in head.split("\r\n") if l.startswith(f"Set-Cookie: {cookie}=")), "none")
            if status != str(v["status"]): why = f"status {status}, expected {v['status']}"
            elif found := [h for h in v.get("absent", []) if h in head]: why = f"unexpected header {found[0]!r}"
            elif "body" in v and body != v["body"]: why = f"body {body!r}, expected {v['body']!r}"
            elif "hex" in v and body.encode("latin-1").hex() != v["hex"]: why = f"body {body[:80]!r}, expected {v['hex'][:80]} in hex"
            elif wanted := [w for w in v.get("matches", []) if not re.search(w, head + "\r\n\r\n" + body)]: why = f"nothing like {wanted[0]!r}"
            elif found := [w for w in v.get("lacks", []) if re.search(w, head + "\r\n\r\n" + body)]: why = f"something like {found[0]!r}"
            elif "headers" in v and (missing := [h for h in v["headers"] if h not in head.split("\r\n")]): why = f"no header {missing[0]!r}"
            if not why and "find" in v: why = find(v["find"], body, kept)
            if not why and "like" in v and not re.search(v["like"], body): why = f"body {body!r}, expected something like {v['like']!r}"
            if not why and "same" in v and kept.setdefault(v["same"], head + body) != head + body: why = f"another answer than before: {head + body!r}"
            if not why and time.monotonic() - began > v.get("within", 60): why = f"it took {time.monotonic() - began:.1f} s"; slow = True
            slow |= time.monotonic() - before > v.get("after", 0) + SLOW
            if why: why = f"visit {n}: {why}; {read(err)[-300:]}"; break
        # A job is answered to nobody, and what it did is on record when it ends. Stopping the server before says nothing about it.
        unfinished = lambda: read(out) != c["expect"].get("stdout", "") or unrecorded(c, events_in(c, d, read(err))) or unlogged(c, log_of(c, d, read(err)), kept)
        until = time.monotonic() + FINISH
        while not why and server.poll() is None and time.monotonic() < until and unfinished(): time.sleep(0.05)
    finally:
        for s in left: s.close()
        for done in begun: why = why or done.result()
        pool.shutdown()
        server.kill(); server.wait(); out.close(); err.close()
    if not why and (told := [t for t in c["expect"].get("never", []) if t in (whole := log_of(c, d, read(err)) + read(err) + read(out)) or t[:1] == "$" and kept.get(t[1:], t) in whole]): why = f"{told[0]!r} stands in the output"
    if not why and not re.search(c["expect"].get("like_log", ""), read(err)): why = f"nothing like {c['expect']['like_log']!r} in the log: {read(err)[-600:]}"
    if why and slow and any("after" in v or "within" in v for v in c["visits"]): raise TooSlow(why)
    why = why or unlogged(c, log_of(c, d, read(err)), kept)
    return why or unrecorded(c, events_in(c, d, read(err))), read(out), read(err)

def log_of(c, d, err):
    """What stands in the log of a deployed program, or else in stderr."""
    if "record" not in c["expect"]: return err
    with open(os.path.join(d, c["expect"]["record"]), encoding="utf-8") as fh: return fh.read()

def unlogged(c, log, kept):
    """What the case wants from its log and does not find, or None."""
    if "lines" not in c["expect"]: return None
    wanted = json.dumps(c["expect"]["lines"])
    for name, value in kept.items(): wanted = wanted.replace("$" + name, value)
    try: lines = [json.loads(line) for line in log.split("\n")[:-1]]
    except ValueError: return f"a line is no JSON in {log!r}"
    if bad := [l for l in lines if not {"kind", "level", "time"} <= set(l)]: return f"a line without its fields: {bad[0]!r}"
    missing = [w for w in json.loads(wanted) if not any(w.items() <= l.items() for l in lines)]
    return f"no line {missing[0]!r} in {lines!r}" if missing else None

def events_in(c, d, err):
    """The record of effects, without the times that a log has before each line."""
    if "record" not in c["expect"]: return err
    lines = log_of(c, d, err).splitlines()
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

@functools.cache
def version(cmd): return subprocess.run([*cmd, "--version"], capture_output=True, encoding="utf-8", check=True).stdout.split()[-1]

# The names of cases that had to run again. A race in Doom that looks like a slow computer shows up here.
REPEATED = set()

def run_case(cmd, c, check_codes):
    """Why the case failed, or None. One about times is repeated if this computer did not keep them."""
    for _ in range(4):
        try: return run_once(cmd, c, check_codes)
        except TooSlow as e: why = str(e)
        REPEATED.add(c["name"])
    return f"this computer was too busy four times: {why}"

def run_once(cmd, c, check_codes):
    """Why the case failed, or None."""
    if "$VERSION" in json.dumps(c): c = json.loads(json.dumps(c).replace("$VERSION", version(tuple(cmd))))
    if "mail" in c: return run_mailing(cmd, c, check_codes)
    if "serve" not in c: return run_alone(cmd, c, check_codes)
    server = Server(c["serve"])
    try:
        # With visits, $PORT is the port of the server that is visited.
        port = "$OUTSIDE" if "visits" in c else "$PORT"
        why = run_alone(cmd, json.loads(json.dumps({k: v for k, v in c.items() if k != "expect"}).replace(port, server.port)) | {"expect": c["expect"]}, check_codes)
    finally: server.close()
    wanted = c["expect"].get("requests", [])
    if not why and server.requests != wanted: why = f"the server received {server.requests!r}, expected {wanted!r}"
    return why

def run_mailing(cmd, c, check_codes):
    """The same for a case with a mail server."""
    box = Mailbox(c["mail"])
    try:
        c = json.loads(json.dumps(c).replace("$MAIL", box.port))
        c["secrets"] = {"MAIL_USER": USER, "MAIL_PASSWORD": PASSWORD, **c.get("secrets", {})}
        c["args"] = [*c.get("args", []), "--mail-roots", ROOT]
        return run_alone(cmd, c, check_codes, box) or box.wrong(c["expect"].get("mail", {}))
    finally: box.close()

def run_alone(cmd, c, check_codes, box=None):
    """Why the case failed, or None."""
    with tempfile.TemporaryDirectory() as d:
        shutil.copytree(os.path.join(HERE, "fixture", "data"), os.path.join(d, "data"))
        try: os.symlink("/etc/passwd", os.path.join(d, "data", "link"))
        except OSError: pass
        # Without visits a case may still need two ports that nobody else has.
        if "steps" in c and "visits" not in c: c = with_ports(c, next(PORTS), next(PORTS))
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
                if "steps" in c: return cmd + c["start"]["args"]
                for name, text in (c.get("files") or {"case.doom": c["source"]}).items():
                    with open(os.path.join(d, name), "w", encoding="utf-8") as fh: fh.write(text)
                if what == "build": return cmd + ["build", *src, "-o", art]
                return cmd + ["run", art, "--root", d, *c.get("args", []), *(x for k, v in c["inputs"].items() for x in ("--input", f"{k}={v}"))]
            why, out, err = visit(cmd, command, c, d, env, box)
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
    print()
    if REPEATED:
        s = "" if len(REPEATED) == 1 else "s"
        print(f"{len(REPEATED)} case{s} repeated because this computer was late: {', '.join(sorted(REPEATED))}")
    print(f"{len(cases) - failed}/{len(cases)} passed")
    return 1 if failed else 0

if __name__ == "__main__":
    sys.exit(main())
