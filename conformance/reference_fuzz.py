#!/usr/bin/env python3
"""Random programs of Part A, with what the Python reference makes of them. fuzz.py runs this.

    python3 conformance/reference_fuzz.py SEED SECONDS COUNT FILE

Each line of FILE is an artifact that the reference compiled, or one whose instructions were changed
afterwards and which its verifier still accepts, together with what the reference's runtime did with it.
The programs only calculate and print: no file, database, network or other program is touched.
Some lists contain themselves many times over. The reference has no limit for the work on them, so a
program that keeps it busy for more than two seconds is left out.
"""
import _thread, html, json, os, random, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "reference"))
sys.dont_write_bytecode = True
import doom

# No input has a line break: `print` writes one beside other text as an escape, which the reference predates (lines.json).
INPUTS, SECRETS, FUEL = {"i": "12"}, {"K": "k3y"}, 3000
TEXTS = ['"a"', '"-7"', '"12"', '"<b>&\'"', '"h\u00e9"', '""', '"x{{y}}"']
PATTERNS = ["[a-z]+", "-?[0-9]+", "(a|b)*", "[-a-zA-Z0-9 <>&']*"]
OPS2 = ["ADD", "SUB", "MUL", "DIV", "MOD", "EQ", "NE", "LT", "LE", "GT", "GE", "INDEX"]
CALLS = ["input", "secret", "print", "respond", "expect", "hash", "len", "str", "int", "push", "html"]

class Writer:
    def __init__(self, r): self.r = r

    def expression(self, d, names):
        r = self.r
        e = lambda: self.expression(d - 1, names)
        if d <= 0 or r.random() < .25:
            return r.choice(["0", "1", "2", "7", "9223372036854775807", "true", "false", "[]", 'input("i")', 'secret("K")', r.choice(TEXTS)] + names * 3)
        k = r.randrange(13)
        if k < 4: return f"({e()} {r.choice(['+', '-', '*', '/', '%', '==', '!=', '<', '<=', '>', '>=', '&&', '||'])} {e()})"
        if k == 4: return f"{r.choice('-!')}{e()}"
        if k == 5: return "[" + ", ".join(e() for _ in range(r.randrange(4))) + "]"
        if k == 6: return f"{e()}[{e()}]"
        if k == 7 and names: return '"' + "".join(r.choice(["{%s}" % r.choice(names), "t", " ", "'"]) for _ in range(r.randrange(1, 4))) + '"'
        if k == 8: return f"{r.choice(['str', 'int', 'len', 'hash'])}({e()})"
        if k == 9: return f"push({e()}, {e()})"
        if k == 10: return f"f{r.randrange(2)}({e()}, {e()})"
        if k == 11: return f'expect({e()}, "{r.choice(PATTERNS)}")'
        return e()

    def statement(self, d, names):
        r = self.r
        k = r.randrange(9)
        e = lambda: self.expression(2, names)
        if k < 3:
            name = r.choice("abcd")
            line = f"let {name} = {e()}"
            if name not in names: names.append(name)
            return line
        if k == 3 and names: return f"{r.choice(names)} = {e()}"
        if k == 4 and d: return f"if {e()} {{ {self.block(d - 1, list(names))} }} else {{ {self.block(d - 1, list(names))} }}"
        if k == 5 and d: return f"let n = 0; while n < {r.randrange(4)} {{ {self.block(d - 1, names + ['n'])}; n = n + 1 }}"
        if k == 6: return f"respond({e()})"
        if k == 7 and names: return 'respond(html("<p>{%s}</p>"))' % r.choice(names)
        return f"print({e()})"

    def block(self, d, names): return "; ".join(self.statement(d, names) for _ in range(self.r.randrange(1, 5)))

    def program(self):
        functions = "".join(f"fn f{i}(a, b) {{ {self.block(1, ['a', 'b'])}; return {self.expression(2, ['a', 'b'])} }}\n" for i in range(2))
        code = functions + f"fn main() {{ {self.block(2, [])} }}\n"
        # Doom refuses a permission that nothing uses, and the reference does not.
        return "module t\n" + 'needs secrets("K")\n' * ("secret(" in code) + code

def change(r, body):
    """Changes instructions, mostly so that the stack still fits."""
    for _ in range(r.randrange(1, 5)):
        f = r.choice(list(body["functions"].values()))
        code = f["code"]
        at = r.randrange(len(code))
        op, a, _ = code[at]
        if op in OPS2: code[at][0] = r.choice(OPS2)
        elif op in ("CONST", "LOAD"):
            if r.random() < .5 and f["nlocals"]: code[at] = ["LOAD", r.randrange(f["nlocals"]), 0]
            else: code[at] = ["CONST", r.randrange(len(body["consts"])), 0]
        elif op == "STORE": code[at][1] = r.randrange(f["nlocals"])
        elif op in ("JMP", "JMPF"): code[at][1] = r.randrange(len(code))
        elif op == "CALLB":
            code[at][1] = r.choice([c for c in CALLS if doom.RUNTIME_ARITY[c] == doom.RUNTIME_ARITY[a]])
        elif op in ("NOT", "NEG"): code[at][0] = r.choice(["NOT", "NEG"])

def known_patterns(body):
    """Whether every pattern is one of the above. Doom's patterns are stricter than those of Python."""
    calls = [(f["code"], i) for f in body["functions"].values() for i, op in enumerate(f["code"]) if op[1] == "expect"]
    before = [code[i - 1] for code, i in calls if i]
    return len(before) == len(calls) and all(op == "CONST" and body["consts"][at] in PATTERNS for op, at, _ in before)

# Doom tells whether a secret is empty and how many items a list of secrets has (SPEC.md section 6.7). The reference hides both,
# so a program that asks is left out.
ASKED = []
same = doom.same
def compared(x, y):
    if any(type(e.v) is str and e.v == "" and e.l == 0 and doom.deep(o) & doom.S for e, o in ((x, y), (y, x))): ASKED.append("empty")
    return same(x, y)
doom.same = compared

class Vm(doom.VM):
    def builtin(self, name, a):
        if name == "len" and type(a[0].v) is tuple and doom.deep(a[0]) & ~a[0].l & doom.S: ASKED.append("how many")
        # A change can make numbers the literal parts of a template. The reference shows them and Doom
        # stops. No compiler makes such a program, so it is left out like a fault of the reference.
        if name == "html" and doom.deep(a[0]) == 0 and isinstance(a[0].v, tuple) and any(type(p.v) is not str for p in a[0].v):
            raise TypeError("a part of a template that is not a text")
        out = super().builtin(name, a) if name not in ("print", "respond", "hash", "str") else None
        # The limit for texts also holds for text forms (SPEC.md section 7). The reference has it for texts that are joined.
        form = doom.text(a[0], redact=name == "print") if out is None else out.v if isinstance(out.v, str) else ""
        if name == "respond" and not isinstance(a[0].v, doom.Html): form = html.escape(form, quote=True)
        if len(form) > doom.MAX_TEXT: raise doom.Trap("string size limit exceeded")
        return super().builtin(name, a) if out is None else out

class Kept(Vm):
    """Text from outside stays untrusted after `expect` and `int`. A program that ends differently here uses such text where Doom
    refuses it and the reference does not."""
    def builtin(self, name, a):
        out = super().builtin(name, a)
        if name in ("expect", "int") and doom.deep(a[0]) & doom.T: out.l |= doom.T
        return out

def tried(r, writer):
    """An artifact and what the reference does with it, or None if the reference refuses the program."""
    try: art = doom.compile_source(writer.program())[0]
    except doom.CompileError: return None
    if r.random() < .5:
        change(r, art["body"])
        art["seal"] = doom.hashlib.sha256(doom.canon(art["body"])).hexdigest()
        try: doom.verify(art)
        except doom.VerifyError: return None
        if not known_patterns(art["body"]): return None
    out = []
    ASKED.clear()
    vm = Vm(art, INPUTS, SECRETS, fuel=FUEL, out=out.append)
    stopped = vm.run() != 0
    if ASKED: return None
    # The reference stops for a fault of its own, too. This document says what should happen instead.
    if stopped and vm.trap.startswith("internal fault"): return None
    again = []
    if (Kept(art, INPUTS, SECRETS, fuel=FUEL, out=again.append).run() != 0, again) != (stopped, out): return None
    return {"artifact": json.dumps(art), "inputs": INPUTS, "secrets": SECRETS, "fuel": FUEL, "stopped": stopped, "stdout": "".join(o + "\n" for o in out)}

class Watch:
    """Interrupts the main thread if one program takes too long."""
    def __init__(self):
        self.lock, self.since = threading.Lock(), None
        threading.Thread(target=self.look, daemon=True).start()

    def look(self):
        while True:
            time.sleep(0.5)
            with self.lock:
                if self.since and time.monotonic() - self.since > 2:
                    self.since = None
                    _thread.interrupt_main()

    def set(self, since):
        with self.lock: self.since = since

    def limited(self, work):
        try:
            self.set(time.monotonic())
            found = work()
            self.set(None)
            return found
        except KeyboardInterrupt: return None

def main(seed, seconds, count, path):
    r = random.Random(seed)
    writer, watch, until = Writer(r), Watch(), time.monotonic() + seconds
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        while count > 0 and time.monotonic() < until:
            found = watch.limited(lambda: tried(r, writer))
            if found:
                f.write(json.dumps(found) + "\n")
                count -= 1

if __name__ == "__main__":
    main(int(sys.argv[1]), float(sys.argv[2]), int(sys.argv[3]), sys.argv[4])
