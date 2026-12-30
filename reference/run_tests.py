#!/usr/bin/env python3
"""Security test suite for the Doom prototype. Run: python3 run_tests.py"""
import copy, hashlib, os, sqlite3, sys, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import doom as P

HERE = os.path.dirname(os.path.abspath(__file__))
results = []

def build(src, key=None): return P.compile_source(src, key)[0]

def run(src_or_art, inputs=None, secrets=None, root=HERE, fuel=200_000):
    art = build(src_or_art) if isinstance(src_or_art, str) else src_or_art
    out = []; vm = P.VM(art, inputs, secrets, root=root, fuel=fuel, out=out.append)
    code = vm.run()
    return code, out, getattr(vm, "trap", None)

def refused(src):
    try: build(src)
    except P.CompileError as e: return " | ".join(m for _, m in getattr(e, "findings", [(0, e.msg)]))
    return None

def reseal(art):
    art["seal"] = hashlib.sha256(P.canon(art["body"])).hexdigest(); return art

def check(group, name, ok, detail=""):
    results.append((group, name, bool(ok)))
    print(f"{'PASS' if ok else 'FAIL'}  [{group}] {name}" + (f"  -- {detail}" if detail and not ok else ""))

DB = '''module t
needs db
fn main() {
    db.exec("CREATE TABLE u (name TEXT, role TEXT)")
    db.exec("INSERT INTO u VALUES ('alice','user')")
    db.exec("INSERT INTO u VALUES ('bob','user')")
    db.exec("INSERT INTO u VALUES ('root','admin')")
    let n = input("n")
    print(len(db.query("SELECT * FROM u WHERE name = '{n}'")))
}'''
ATTACK = "x' OR '1'='1"

# --- baseline: the same handler written with string concatenation in a conventional language
con = sqlite3.connect(":memory:"); con.execute("CREATE TABLE u (name TEXT, role TEXT)")
con.executemany("INSERT INTO u VALUES (?,?)", [("alice", "user"), ("bob", "user"), ("root", "admin")])
leak = len(con.execute("SELECT * FROM u WHERE name = '" + ATTACK + "'").fetchall())
check("baseline", "string-built SQL in Python leaks all 3 rows", leak == 3)

# --- injection
c, out, _ = run(DB, {"n": "alice"}); check("injection", "SQL: legitimate lookup returns 1 row", out == ["1"])
c, out, _ = run(DB, {"n": ATTACK}); check("injection", "SQL: injection payload returns 0 rows", out == ["0"])
check("injection", "SQL: query text built from data is refused at compile time",
      refused('module t needs db fn main() { let q = input("q") db.query(q) }'))
check("injection", "SQL: interpolation inside a quoted fragment is refused",
      refused('module t needs db fn main() { let q = input("q") db.query("SELECT 1 WHERE a LIKE \'%{q}%\'") }'))
XSS = 'module t fn main() { let n = input("n") respond(html("<p>{n}</p>")) respond(n) }'
c, out, _ = run(XSS, {"n": "<script>alert(1)</script>"})
check("injection", "XSS: template interpolation is escaped", "<script>" not in out[0] and "&lt;script&gt;" in out[0])
check("injection", "XSS: raw untrusted string is escaped at the response sink", "<script>" not in out[1])
STORED = '''module t needs db fn main() {
  db.exec("CREATE TABLE c (body TEXT)") let b = input("b") db.exec("INSERT INTO c VALUES ('{b}')")
  let rows = db.query("SELECT body FROM c") let x = rows[0][0] respond(html("<li>{x}</li>")) }'''
c, out, _ = run(STORED, {"b": "<img src=x onerror=alert(1)>"})
check("injection", "XSS: stored payload read back from the database is escaped", "<img" not in out[0])
CMD = 'module t needs exec("echo") fn main() { print(exec("echo", [input("a")])) }'
c, out, _ = run(CMD, {"a": "hi; cat /etc/passwd"})
check("injection", "command: shell metacharacters stay one inert argument", out == ["hi; cat /etc/passwd\n"])
c, out, trap = run(CMD, {"a": "-n"}); check("injection", "command: untrusted option-like argument traps", c == 3)
check("injection", "command: program not in the manifest is refused",
      refused('module t needs exec("echo") fn main() { exec("rm", ["-rf", "/"]) }'))

# --- secrets
SEC = 'module t needs secrets("K") fn main() { let k = secret("K") print(k) print("id {k}") print([1, k]) print(hash(k)) }'
c, out, _ = run(SEC, secrets={"K": "hunter2"})
check("secrets", "printing a secret is redacted, including inside strings and lists",
      all("hunter2" not in o for o in out) and out[0] == "[REDACTED]")
check("secrets", "hash of a secret is usable", len(out[3]) == 64)
check("secrets", "secret to network is refused at compile time",
      refused('module t needs secrets("K"), net("a.example") fn main() { net.send("a.example", secret("K")) }'))
check("secrets", "secret laundered through a helper function is still refused",
      refused('module t needs secrets("K"), net("a.example") fn w(x) { return "v={x}" } fn main() { net.send("a.example", w(secret("K"))) }'))
check("secrets", "secret laundered through recursion is still refused",
      refused('module t needs secrets("K"), net("a.example") fn r(x, n) { if n == 0 { return x } return r(x, n - 1) } fn main() { net.send("a.example", r(secret("K"), 3)) }'))
check("secrets", "secret into a response, a file or the database is refused",
      refused('module t needs secrets("K") fn main() { respond(secret("K")) }') and
      refused('module t needs secrets("K"), db fn main() { let k = secret("K") db.exec("INSERT INTO t VALUES (\'{k}\')") }'))
check("secrets", "undeclared secret name is refused",
      refused('module t needs secrets("K") fn main() { print(secret("OTHER")) }'))

# --- capabilities / least privilege
check("capabilities", "effect without a declared capability is refused",
      refused('module t fn main() { fs.read("data/notes.txt") }'))
check("capabilities", "undeclared network host is refused",
      refused('module t needs net("a.example") fn main() { net.send("b.example", "x") }'))
check("capabilities", "untrusted value choosing the destination (SSRF) is refused",
      refused('module t needs net("a.example") fn main() { net.send(input("h"), "x") }'))
check("capabilities", "SSRF through a helper function is refused",
      refused('module t needs net("a.example") fn pick() { return input("h") } fn main() { net.send(pick(), "x") }'))
FS = 'module t needs fs.read("data/") fn main() { print(fs.read(input("p"))) }'
c, out, _ = run(FS, {"p": "data/notes.txt"}); check("capabilities", "file inside the declared root is readable", c == 0)
c, out, trap = run(FS, {"p": "data/../../../etc/passwd"}); check("capabilities", "path traversal traps", c == 3 and not out)
c, out, trap = run(FS, {"p": "/etc/passwd"}); check("capabilities", "absolute path outside the root traps", c == 3 and not out)
with tempfile.TemporaryDirectory() as d:
    os.mkdir(os.path.join(d, "data")); os.symlink("/etc/passwd", os.path.join(d, "data", "link"))
    c, out, trap = run(FS, {"p": "data/link"}, root=d)
    check("capabilities", "symlink out of the declared root traps", c == 3 and not out)

# --- memory and arithmetic safety, resource limits
def traps(body, needle, **kw):
    c, out, trap = run("module t fn main() { " + body + " }", **kw)
    return c == 3 and needle in (trap or "")
check("safety", "integer overflow traps instead of wrapping", traps("let x = 9223372036854775807 print(x + 1)", "overflow"))
check("safety", "out-of-bounds index traps", traps("let a = [1, 2] print(a[2])", "out of bounds"))
check("safety", "negative index traps", traps("let a = [1, 2] print(a[0 - 1])", "out of bounds"))
check("safety", "division by zero traps", traps("print(1 / (1 - 1))", "division"))
check("safety", "infinite loop is stopped by the instruction budget", traps("while true { }", "budget"))
check("safety", "unbounded recursion is stopped", run("module t fn f(n) { return f(n + 1) } fn main() { f(0) }")[0] == 3)
check("safety", "runaway allocation is stopped", traps('let s = "aaaaaaaaaaaaaaaa" while true { s = s + s }', "limit"))
check("safety", "variable not assigned on every path is refused",
      refused('module t fn main() { if input("a") == "1" { let x = 1 } print(x) }'))
check("safety", "type confusion traps", traps('print(1 + "a")', "integers"))
check("safety", "input validation by parsing: int() rejects non-numbers", traps('print(int(input("n")))', "not an integer", inputs={"n": "1; DROP"}))

# --- artifact integrity: the runtime does not trust the compiler or the file
art = build(DB)
t = copy.deepcopy(art); t["body"]["manifest"]["net"] = ["evil.example"]
try: P.verify(t); ok = False
except P.VerifyError as e: ok = "seal" in str(e)
check("artifact", "edited artifact fails the seal check", ok)

def rejected(a, **kw):
    try: P.verify(a, **kw); return False
    except P.VerifyError: return True

f = copy.deepcopy(art); code = f["body"]["functions"]["main"]["code"]
for ins in code:                                    # keep jump targets valid after the insertion
    if ins[0] in ("JMP", "JMPF"): ins[1] += 4
code[0:0] = [["CONST", 0, 0], ["CONST", 0, 0], ["CALLB", "net.send", 2], ["POP", 0, 0]]; reseal(f)
try: P.verify(f); why = ""
except P.VerifyError as e: why = str(e)
check("artifact", "forged + re-sealed bytecode using an ungranted capability is rejected by the verifier", "without capability 'net'" in why, why)
f = copy.deepcopy(art); f["body"]["functions"]["main"]["code"][0] = ["JMP", 9999, 0]; reseal(f)
check("artifact", "forged jump outside the function is rejected", rejected(f))
f = copy.deepcopy(art); f["body"]["functions"]["main"]["code"].insert(0, ["POP", 0, 0]); reseal(f)
check("artifact", "forged stack underflow is rejected", rejected(f))
f = copy.deepcopy(art); f["body"]["functions"]["main"]["code"][0] = ["SYSCALL", 0, 0]; reseal(f)
check("artifact", "unknown opcode is rejected", rejected(f))
f = copy.deepcopy(art); f["body"]["functions"]["main"]["code"][0] = ["LOAD", 400, 0]; reseal(f)
check("artifact", "out-of-range local slot is rejected", rejected(f))

# Forged bytecode that the verifier accepts (db is granted) but that feeds untrusted text in as SQL:
body = {"magic": "DOOMED", "version": 1, "module": "forged", "manifest": {"db": []}, "verdict": {},
        "consts": ["CREATE TABLE u (a TEXT)", "q", "SELECT * FROM u WHERE a = '", "'", None],
        "functions": {"main": {"params": 0, "nlocals": 0, "code": [
            ["CONST", 0, 0], ["MKLIST", 0, 0], ["CALLB", "db.exec", 2], ["POP", 0, 0],
            ["CONST", 2, 0], ["CONST", 1, 0], ["CALLB", "input", 1], ["CONST", 3, 0], ["CONCAT", 3, 0],
            ["MKLIST", 0, 0], ["CALLB", "db.query", 2], ["POP", 0, 0], ["CONST", 4, 0], ["RET", 0, 0]]}}}
forged = reseal({"body": body, "seal": ""})
ok = not rejected(forged)
c, out, trap = run(forged, {"q": ATTACK})
check("artifact", "hand-written bytecode that concatenates input into SQL is stopped by runtime labels",
      ok and c == 3 and "non-constant" in (trap or ""), trap)

key = b"build-server-key"
signed = build(DB, key)
check("artifact", "signed artifact verifies under the build key", not rejected(signed, key=key, require_signature=True))
check("artifact", "unsigned artifact is refused when signatures are required", rejected(art, key=key, require_signature=True))
check("artifact", "re-sealed forgery is refused when signatures are required", rejected(forged, key=key, require_signature=True))
t = copy.deepcopy(signed); t["body"]["manifest"]["net"] = ["evil.example"]; reseal(t)
check("artifact", "re-sealed edit of a signed artifact fails the signature check", rejected(t, key=key, require_signature=True))

# --- functional sanity
c, out, _ = run(open(os.path.join(HERE, "examples", "hello.doom")).read())
check("functional", "recursion, loops and lists compute correctly", out == ["fib: [0, 1, 1, 2, 3, 5, 8, 13, 21, 34]"])
c, out, _ = run('module t fn main() { let a = 7 print(a * 6 - 2 == 40 && !(a < 3) || false) print(expect(input("u"), "[a-z]+")) }', {"u": "alice"})
check("functional", "operators, short-circuit logic and expect()", out == ["true", "alice"])

groups = {}
for g, _, ok in results: groups.setdefault(g, [0, 0]); groups[g][0] += ok; groups[g][1] += 1
print("\n" + "  ".join(f"{g}: {a}/{b}" for g, (a, b) in groups.items()))
failed = [n for _, n, ok in results if not ok]
print(f"{len(results) - len(failed)}/{len(results)} passed"); sys.exit(1 if failed else 0)
