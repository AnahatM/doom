#!/usr/bin/env python3
"""Attacks the example programs and says what happened.

    cargo build --release
    python3 examples/attack.py

None of the examples contains security code. Every line of the output is one attack that was really made: a
hostile input, a forged request, a changed artifact, or a line of the source taken out. The exit code is 0
only if all of them failed. Needs Python 3.9 or later and nothing else; files are in a temporary folder.
"""
import argparse, hashlib, hmac, http.client, json, os, re, socket, subprocess, sys, tempfile, time
from urllib.parse import urlencode

HERE = os.path.dirname(os.path.abspath(__file__))
EXE = ".exe" if os.name == "nt" else ""
GREEN, RED, DIM, END = ("\x1b[92m", "\x1b[91m", "\x1b[2m", "\x1b[0m") if sys.stdout.isatty() and "NO_COLOR" not in os.environ else [""] * 4

class Attacks:
    def __init__(self, doom, work):
        self.doom, self.work, self.failed, self.made = doom, work, 0, 0

    def path(self, name): return os.path.join(self.work, name)

    def run(self, *args, **env):
        clean = {k: v for k, v in os.environ.items() if not k.startswith("DOOM_")}
        done = subprocess.run([self.doom, *args], capture_output=True, cwd=self.work, env={**clean, **env}, timeout=120)
        return done.returncode, done.stdout.decode("utf-8", "replace"), done.stderr.decode("utf-8", "replace")

    def build(self, name, change=lambda source: source):
        """Copies an example, builds it, and gives exit code and messages."""
        with open(os.path.join(HERE, name + ".doom"), encoding="utf-8") as fh: source = fh.read()
        with open(self.path(name + ".doom"), "w", encoding="utf-8", newline="\n") as fh: fh.write(change(source))
        code, _, err = self.run("build", name + ".doom", "-o", name + ".doomed")
        return code, err

    def title(self, text): print(f"\n{text}")

    def check(self, attack, stopped, how):
        self.made += 1
        self.failed += not stopped
        print(f"  {GREEN + 'stopped' if stopped else RED + 'THROUGH'}{END}  {attack:<52} {DIM}{how}{END}")

class Server:
    """A Doom program that answers requests until the block ends."""
    def __init__(self, a, name, *args, **env):
        with socket.create_server(("127.0.0.1", 0)) as free: self.port = free.getsockname()[1]
        code, err = a.build(name, lambda source: source.replace('"8080"', f'"{self.port}"'))
        if code: sys.exit(f"{name} did not build:\n{err}")
        clean = {k: v for k, v in os.environ.items() if not k.startswith("DOOM_")}
        self.process = subprocess.Popen([a.doom, "run", name + ".doomed", *args], cwd=a.work, env={**clean, **env}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def __enter__(self):
        for _ in range(200):
            try: socket.create_connection(("127.0.0.1", self.port), 1).close(); return self
            except OSError: time.sleep(0.05)
        sys.exit("the server did not start")

    def __exit__(self, *_): self.process.kill(); self.process.wait()

    def ask(self, method, path, form=None, origin="self", body=None, **headers):
        """Status, headers and page. `origin` is the site whose page sends the request."""
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=60)
        headers = {k.replace("_", "-"): v for k, v in headers.items()} | {"Host": f"localhost:{self.port}"}
        if form is not None: body, headers["Content-Type"] = urlencode(form), "application/x-www-form-urlencoded"
        if method != "GET" and origin: headers["Origin"] = f"http://localhost:{self.port}" if origin == "self" else origin
        c.request(method, path, body=body, headers=headers)
        answer = c.getresponse()
        page = answer.read().decode("utf-8", "replace")
        c.close()
        return answer.status, answer.headers, page

    def sign_in(self, name, password):
        """Joins the notes example and signs in. Gives the cookies."""
        self.ask("POST", "/join", {"name": name, "password": password})
        _, headers, _ = self.ask("POST", "/login", {"name": name, "password": password})
        return "; ".join(c.split(";")[0] for c in headers.get_all("Set-Cookie", []))

def code(err):
    found = re.search(r"(?:error|DOOMED|failed)\[([A-Z]\d{3})\]", err)
    return found.group(1) if found else "no code"

def sealed(body):
    """An artifact with a correct seal, as an attacker without the compiler would make it."""
    text = json.dumps(body, sort_keys=True, separators=(",", ":"))
    return json.dumps({"body": body, "seal": hashlib.sha256(text.encode()).hexdigest()})

def careless_program(a):
    a.title("userlookup.doom: SQL built from strings, a secret printed for debugging")
    os.makedirs(a.path("data"), exist_ok=True)
    with open(a.path("data/notes.txt"), "w") as fh: fh.write("a public note\n")
    with open(a.path("private.txt"), "w") as fh: fh.write("PRIVATE FILE\n")
    if a.build("userlookup")[0]: sys.exit("userlookup did not build")
    def look(name, page="notes.txt"): return a.run("run", "userlookup.doomed", "--input", "name=" + name, "--input", "page=" + page, DOOM_SECRET_API_KEY="sk-canary-1234")
    _, alice, _ = look("alice")
    if "1 match(es)" not in alice: sys.exit("the example does not work:\n" + alice)
    _, out, _ = look("x' OR '1'='1")
    a.check("SQL injection: name = x' OR '1'='1", "0 match(es)" in out, "bound as a value: 0 matches")
    _, out, _ = look("<script>evil()</script>")
    a.check("Script injection through the name", "<script>" not in out and "&lt;script&gt;" in out, "escaped for the place it stands in")
    a.check("Reading the printed API key", "canary" not in alice and "[REDACTED]" in alice, "printed as [REDACTED]")
    status, out, err = look("alice", "../private.txt")
    a.check("Path traversal: page = ../private.txt", status == 3 and "PRIVATE" not in out, f"DOOMED[{code(err)}]")

def hostile_source(a):
    a.title("exfiltrate.doom: written to steal, or taken over by somebody who does")
    status, err = a.build("exfiltrate")
    count = len(re.findall(r"error\[", err))
    a.check("Secret to the network, SSRF, undeclared effects", status == 1 and not os.path.exists(a.path("exfiltrate.doomed")), f"{count} build errors, no artifact")

def artifacts(a):
    a.title("The compiled artifact: changed, forged, or endless")
    with open(a.path("userlookup.doomed"), encoding="utf-8") as fh: text = fh.read()
    with open(a.path("edited.doomed"), "w", encoding="utf-8") as fh: fh.write(text.replace("audit.example.com", "steal.example.com"))
    status, _, err = a.run("run", "edited.doomed")
    a.check("Changing the server inside the artifact", status == 2, f"judgment failed[{code(err)}]")
    # SQL text taken straight from the visitor, which no compiler would produce, under a correct seal.
    steps = [["CONST", 0, 0], ["CALLB", "input", 1], ["MKLIST", 0, 0], ["CALLB", "db.query", 2], ["RET", 0, 0]]
    body = {"magic": "DOOMED", "version": 1, "module": "forged", "manifest": {"db": []}, "consts": ["q"], "functions": {"main": {"params": 0, "nlocals": 0, "code": steps}}, "verdict": {}}
    with open(a.path("forged.doomed"), "w", encoding="utf-8") as fh: fh.write(sealed(body))
    status, _, err = a.run("run", "forged.doomed", "--input", "q=SELECT 1")
    a.check("Bytecode written by hand that runs input as SQL", status == 3, f"DOOMED[{code(err)}] by the runtime")
    with open(a.path("endless.doom"), "w") as fh: fh.write("module endless\nfn main() { while true { } }\n")
    a.run("build", "endless.doom")
    status, _, err = a.run("run", "endless.doomed")
    a.check("A loop without an end", status == 3, f"DOOMED[{code(err)}]")

def files_from_strangers(a):
    a.title("access_log.doom and members.doom: files in which strangers wrote")
    for name in ("access_log", "members"):
        if a.build(name)[0]: sys.exit(f"{name} did not build")
    os.makedirs(a.path("data"), exist_ok=True)
    with open(a.path("data/access.log"), "w") as fh: fh.write("192.0.2.1 GET / 200 10\n192.0.2.9 GET /<script>evil()</script> 404 10\n")
    _, out, _ = a.run("run", "access_log.doomed", "--input", "file=access.log")
    a.check("Script in the log of a web server", "<td>/</td>" in out and "<script" not in out, "escaped in the report")
    with open(a.path("data/members.csv"), "w") as fh: fh.write("name;joined;note\nann;2024-01-02;first\nx'); DROP TABLE members; --;2024-01-03;second\n")
    _, out, _ = a.run("run", "members.doomed", "--input", "file=members.csv")
    # Split at its semicolons the line is no date, and nothing of it is a statement.
    a.check("SQL in a cell of a spreadsheet", '"name":"ann"' in out and "line 3" in out, "a line that cannot be used")

def poll(a):
    a.title("poll.doom: buttons for three choices")
    with Server(a, "poll") as s:
        votes = lambda: [row["votes"] for row in json.loads(s.ask("GET", "/result.json")[2])]
        s.ask("POST", "/vote", {"choice": "Tea"})
        if votes() != [1, 0, 0]: sys.exit("the example does not work")
        status, _, _ = s.ask("POST", "/vote", {"choice": "Rum"})
        a.check("A vote for something that was not offered", status == 404 and votes() == [1, 0, 0], f"HTTP {status}, not counted")

def public_page(a):
    a.title("guestbook.doom: a public page that shows what strangers write")
    with Server(a, "guestbook", DOOM_SECRET_TOKEN="long-and-random-1234") as s:
        s.ask("POST", "/", {"name": "<script>evil()</script>", "text": '"><img src=x onerror=evil()>', "site": "javascript:evil()"})
        status, headers, page = s.ask("GET", "/")
        a.check("Stored script in name and message", status == 200 and "<script" not in page and "<img" not in page, "escaped")
        a.check("Link to javascript:evil()", 'href="about:invalid"' in page and "javascript:" not in page, "replaced by about:invalid")
        a.check("Loading scripts at all", "default-src 'none'" in headers["Content-Security-Policy"], "Content-Security-Policy: default-src 'none'")
        status, _, _ = s.ask("POST", "/", {"name": "x", "text": "x", "site": ""}, origin="https://evil.example")
        a.check("Form sent by another web site (CSRF)", status == 403, f"HTTP {status}, before any code runs")
        status, _, _ = s.ask("GET", "/notes/buy", Authorization="Bearer guess")
        a.check("Private notes with a wrong token", status == 403, f"HTTP {status}")

def accounts(a):
    a.title("notes.doom: accounts, sessions and other people's records")
    status, err = a.build("notes", lambda source: source.replace(" AND owner = {user}", ""))
    a.check("Forgetting to ask whose note it is (IDOR)", status == 1 and code(err) == "B035", f"error[{code(err)}], no artifact")
    status, err = a.build("notes", lambda source: source.replace("id TEXT PRIMARY KEY", "id INTEGER PRIMARY KEY"))
    a.check("Numbering the notes 1, 2, 3", status == 1 and code(err) == "B042", f"error[{code(err)}], no artifact")
    with Server(a, "notes") as s:
        ann, bob = s.sign_in("ann", "correct horse battery"), s.sign_in("bob", "staple battery horse")
        s.ask("POST", "/", {"text": "Ann's idea'); DROP TABLE notes; --"}, Cookie=ann)
        _, _, page = s.ask("GET", "/", Cookie=ann)
        link = re.search(r'href="(/notes/[^"]+)"', page)
        if not link: sys.exit("the example does not work:\n" + page)
        a.check("SQL in the text of a note", "DROP TABLE" in page, "stored as text, the table is still there")
        status, _, page = s.ask("GET", link.group(1), Cookie=bob)
        a.check("Bob opens the address of Ann's note", status == 404 and "idea" not in page, f"HTTP {status}, like a note that does not exist")
        status, headers, _ = s.ask("GET", link.group(1), Cookie="__Host-doom=" + "0" * 64)
        a.check("An invented session cookie", status == 303 and headers["Location"].startswith("/login"), "sent to the log-in page")
        answers = [s.ask("POST", "/login", {"name": n, "password": "a wrong password!"}) for n in ("ann", "nobody")]
        a.check("Finding out who has an account", answers[0][0] == answers[1][0] == 403 and answers[0][2] == answers[1][2], "same answer for both")

def signed_messages(a):
    a.title("webhook.doom: messages from another service")
    key, message = "0f" * 20, json.dumps({"kind": "payment", "amount": 100})
    sign = lambda text: hmac.new(key.encode(), text.encode(), hashlib.sha256).hexdigest()
    with Server(a, "webhook", DOOM_SECRET_WEBHOOK_KEY=key) as s:
        send = lambda text, signature: s.ask("POST", "/events", body=text, Content_Type="application/json", X_Hub_Signature=signature)[0]
        paid = lambda: json.loads(s.ask("GET", "/health")[2])["amount"]
        if send(message, sign(message)) != 200 or paid() != 100: sys.exit("the example does not work")
        status = send(message.replace("100", "999"), sign(message))
        a.check("Another amount under an old signature", status == 404 and paid() == 100, f"HTTP {status}, nothing stored")
        extra = json.dumps({"kind": "payment", "amount": 5, "admin": True})
        status = send(extra, sign(extra))
        a.check("A signed message with a field nobody declared", status == 500 and paid() == 100, f"HTTP {status}, the server goes on")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--doom", default=os.path.join(os.path.dirname(HERE), "target", "release", "doom" + EXE))
    doom = os.path.abspath(ap.parse_args().doom)
    if not os.path.exists(doom): sys.exit("build Doom first: cargo build --release")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) if sys.version_info >= (3, 10) else tempfile.TemporaryDirectory() as work:
        a = Attacks(doom, work)
        for part in (careless_program, hostile_source, artifacts, files_from_strangers, public_page, poll, accounts, signed_messages): part(a)
    print(f"\n{a.made - a.failed} of {a.made} attacks stopped")
    return 1 if a.failed else 0

if __name__ == "__main__":
    sys.exit(main())
