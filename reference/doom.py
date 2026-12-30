#!/usr/bin/env python3
"""Doom: a research prototype of an "inside-out" secure language.

One file, standard library only. Pipeline:

    source (.doom) --build--> sealed artifact (.doomed) --judge--> VM

  build   lex, parse, static security analysis (labels + capabilities),
          automatic hardening of sinks, code generation, seal + verdict
  judge   seal/signature check and bytecode verification (no trust in the compiler)
  run     deny-by-default capability runtime with dynamic labels, checked
          arithmetic, bounds checks, resource budgets and an audit log

This is a research prototype. It has not been audited. Do not use it in production.
"""
import argparse, hashlib, hmac, html as _html, json, os, re, sqlite3, subprocess, sys

VERSION = 1
MAGIC = "DOOMED"
INT_MIN, INT_MAX = -(2 ** 63), 2 ** 63 - 1
T, S = 1, 2                      # label bits: T = untrusted (tainted), S = secret
MAX_DEPTH, MAX_ITEMS, MAX_TEXT = 200, 100_000, 1_000_000
DEFAULT_FUEL = 2_000_000

CAPS = {"db", "fs.read", "fs.write", "exec", "net", "secrets"}
# name: (source arity, required capability)
BUILTINS = {
    "input": (1, None), "secret": (1, "secrets"), "print": (1, None), "respond": (1, None),
    "html": (1, None), "expect": (2, None), "hash": (1, None), "len": (1, None),
    "str": (1, None), "int": (1, None), "push": (2, None),
    "db.query": (1, "db"), "db.exec": (1, "db"),
    "fs.read": (1, "fs.read"), "fs.write": (2, "fs.write"),
    "exec": (2, "exec"), "net.send": (2, "net"),
}
RUNTIME_ARITY = {k: v[0] for k, v in BUILTINS.items()}
RUNTIME_ARITY.update({"html": 2, "db.query": 2, "db.exec": 2})   # (template, values)

KEYWORDS = {"module", "needs", "fn", "let", "if", "else", "while", "return", "true", "false"}
PUNCT2 = {"==", "!=", "<=", ">=", "&&", "||"}
PUNCT1 = set("(){}[],.=<>+-*/%!;")
BINOPS = {"+": "ADD", "-": "SUB", "*": "MUL", "/": "DIV", "%": "MOD", "==": "EQ", "!=": "NE",
          "<": "LT", "<=": "LE", ">": "GT", ">=": "GE"}
ARITH = {"ADD", "SUB", "MUL", "DIV", "MOD"}
CMP = {"EQ", "NE", "LT", "LE", "GT", "GE"}
# opcode: stack effect (None = depends on operand)
OPS = {"CONST": 1, "LOAD": 1, "STORE": -1, "POP": -1, "NOT": 0, "NEG": 0, "JMP": 0, "JMPF": -1,
       "CALL": None, "CALLB": None, "RET": -1, "MKLIST": None, "INDEX": -1, "CONCAT": None}
OPS.update({o: -1 for o in ARITH | CMP})
POPS = {"CONST": 0, "LOAD": 0, "STORE": 1, "POP": 1, "NOT": 1, "NEG": 1, "JMP": 0, "JMPF": 1, "RET": 1, "INDEX": 2}
POPS.update({o: 2 for o in ARITH | CMP})
NO_PUSH = {"STORE", "POP", "JMP", "JMPF", "RET"}


class CompileError(Exception):
    def __init__(self, msg, line=0):
        super().__init__(msg); self.msg = msg; self.line = line

class VerifyError(Exception): pass
class Trap(Exception): pass


# ------------------------------------------------------------------ lexer
def lex_string(src, i, line):
    parts, buf, n = [], [], len(src)
    esc = {"n": "\n", "t": "\t", '"': '"', "\\": "\\"}
    while True:
        if i >= n or src[i] == "\n":
            raise CompileError("unterminated string", line)
        c = src[i]
        if c == '"':
            i += 1; break
        if c == "\\":
            e = src[i + 1:i + 2]
            if e not in esc: raise CompileError("unknown escape in string", line)
            buf.append(esc[e]); i += 2; continue
        if c == "{":
            if src[i + 1:i + 2] == "{": buf.append("{"); i += 2; continue
            j = src.find("}", i)
            name = src[i + 1:j] if j > 0 else ""
            if not re.fullmatch(r"[A-Za-z_]\w*", name):
                raise CompileError("interpolation must be {identifier}; write {{ for a literal brace", line)
            parts.append(("lit", "".join(buf))); buf = []
            parts.append(("hole", name)); i = j + 1; continue
        if c == "}":
            if src[i + 1:i + 2] == "}": buf.append("}"); i += 2; continue
            raise CompileError("single '}' in string; write }} for a literal brace", line)
        buf.append(c); i += 1
    parts.append(("lit", "".join(buf)))
    return parts, i            # always lit, hole, lit, ..., lit


def lex(src):
    toks, i, line, n = [], 0, 1, len(src)
    while i < n:
        c = src[i]
        if c == "\n": line += 1; i += 1; continue
        if c.isspace(): i += 1; continue
        if src.startswith("//", i):
            while i < n and src[i] != "\n": i += 1
            continue
        if c.isdigit():
            j = i
            while j < n and src[j].isdigit(): j += 1
            v = int(src[i:j])
            if v > INT_MAX: raise CompileError("integer literal out of range", line)
            toks.append(("int", v, line)); i = j; continue
        if c.isalpha() or c == "_":
            j = i
            while j < n and (src[j].isalnum() or src[j] == "_"): j += 1
            w = src[i:j]
            toks.append(("kw" if w in KEYWORDS else "id", w, line)); i = j; continue
        if c == '"':
            parts, i = lex_string(src, i + 1, line)
            toks.append(("str", parts, line)); continue
        if src[i:i + 2] in PUNCT2: toks.append(("p", src[i:i + 2], line)); i += 2; continue
        if c in PUNCT1: toks.append(("p", c, line)); i += 1; continue
        raise CompileError(f"unexpected character {c!r}", line)
    toks.append(("eof", "end of file", line))
    return toks


# ------------------------------------------------------------------ parser
class Parser:
    def __init__(self, toks): self.t = toks; self.i = 0
    def peek(self): return self.t[self.i]
    def nxt(self): t = self.t[self.i]; self.i += 1; return t
    def at(self, kind, val=None):
        t = self.t[self.i]; return t[0] == kind and (val is None or t[1] == val)
    def eat(self, kind, val=None):
        if self.at(kind, val): return self.nxt()
        t = self.peek()
        raise CompileError(f"expected {val or kind}, found {t[1] if t[0] != 'str' else 'string'!r}", t[2])

    def plain(self):
        t = self.eat("str")
        if len(t[1]) != 1: raise CompileError("a plain string literal is required here", t[2])
        return t[1][0][1]

    def program(self):
        self.eat("kw", "module"); name = self.eat("id")[1]
        caps, fns = {}, {}
        while self.at("kw", "needs"):
            self.nxt()
            while True:
                t = self.eat("id"); cn = t[1]
                if self.at("p", "."): self.nxt(); cn += "." + self.eat("id")[1]
                if cn not in CAPS: raise CompileError(f"unknown capability '{cn}'", t[2])
                params = caps.setdefault(cn, [])
                if self.at("p", "("):
                    self.nxt()
                    while True:
                        params.append(self.plain())
                        if self.at("p", ","): self.nxt(); continue
                        break
                    self.eat("p", ")")
                if self.at("p", ","): self.nxt(); continue
                break
        while not self.at("eof"):
            f = self.fn()
            if f["name"] in fns: raise CompileError(f"duplicate function '{f['name']}'", f["line"])
            fns[f["name"]] = f
        return {"name": name, "caps": caps, "fns": fns}

    def fn(self):
        line = self.eat("kw", "fn")[2]; name = self.eat("id")[1]
        if name in BUILTINS: raise CompileError(f"'{name}' is a built-in and cannot be redefined", line)
        self.eat("p", "("); params = []
        while not self.at("p", ")"):
            p = self.eat("id")[1]
            if p in params: raise CompileError(f"duplicate parameter '{p}'", line)
            params.append(p)
            if not self.at("p", ")"): self.eat("p", ",")
        self.eat("p", ")")
        return {"name": name, "params": params, "body": self.block(), "line": line}

    def block(self):
        self.eat("p", "{"); out = []
        while not self.at("p", "}"): out.append(self.stmt())
        self.eat("p", "}")
        return out

    def stmt(self):
        t = self.peek(); line = t[2]
        if self.at("kw", "let"):
            self.nxt(); name = self.eat("id")[1]; self.eat("p", "=")
            st = {"k": "let", "name": name, "e": self.expr(), "line": line}
        elif self.at("kw", "if"):
            return self.if_stmt()
        elif self.at("kw", "while"):
            self.nxt(); c = self.expr()
            return {"k": "while", "c": c, "body": self.block(), "line": line}
        elif self.at("kw", "return"):
            self.nxt()
            e = None if (self.at("p", "}") or self.at("p", ";")) else self.expr()
            st = {"k": "return", "e": e, "line": line}
        elif t[0] == "id" and self.t[self.i + 1][:2] == ("p", "="):
            self.nxt(); self.nxt()
            st = {"k": "assign", "name": t[1], "e": self.expr(), "line": line}
        else:
            st = {"k": "expr", "e": self.expr(), "line": line}
        if self.at("p", ";"): self.nxt()
        return st

    def if_stmt(self):
        line = self.eat("kw", "if")[2]; c = self.expr(); then = self.block(); els = []
        if self.at("kw", "else"):
            self.nxt()
            els = [self.if_stmt()] if self.at("kw", "if") else self.block()
        return {"k": "if", "c": c, "then": then, "else": els, "line": line}

    def expr(self): return self.binary(0)

    LEVELS = [("||",), ("&&",), ("==", "!="), ("<", "<=", ">", ">="), ("+", "-"), ("*", "/", "%")]

    def binary(self, lvl):
        if lvl == len(self.LEVELS): return self.unary()
        left = self.binary(lvl + 1)
        while self.peek()[0] == "p" and self.peek()[1] in self.LEVELS[lvl]:
            t = self.nxt()
            left = {"k": "bin", "op": t[1], "l": left, "r": self.binary(lvl + 1), "line": t[2]}
        return left

    def unary(self):
        t = self.peek()
        if t[0] == "p" and t[1] in ("-", "!"):
            self.nxt(); return {"k": "un", "op": t[1], "e": self.unary(), "line": t[2]}
        e = self.primary()
        while self.at("p", "["):
            line = self.nxt()[2]; i = self.expr(); self.eat("p", "]")
            e = {"k": "idx", "e": e, "i": i, "line": line}
        return e

    def primary(self):
        t = self.nxt(); kind, val, line = t
        if kind == "int": return {"k": "int", "v": val, "line": line}
        if kind == "str": return {"k": "str", "parts": val, "line": line}
        if kind == "kw" and val in ("true", "false"): return {"k": "bool", "v": val == "true", "line": line}
        if kind == "p" and val == "(":
            e = self.expr(); self.eat("p", ")"); return e
        if kind == "p" and val == "[":
            items = []
            while not self.at("p", "]"):
                items.append(self.expr())
                if not self.at("p", "]"): self.eat("p", ",")
            self.eat("p", "]")
            return {"k": "list", "items": items, "line": line}
        if kind == "id":
            name = val
            if self.at("p", "."): self.nxt(); name += "." + self.eat("id")[1]
            if self.at("p", "("):
                self.nxt(); args = []
                while not self.at("p", ")"):
                    args.append(self.expr())
                    if not self.at("p", ")"): self.eat("p", ",")
                self.eat("p", ")")
                return {"k": "call", "name": name, "args": args, "line": line}
            if "." in name: raise CompileError(f"'{name}' must be called", line)
            return {"k": "var", "name": name, "line": line}
        raise CompileError(f"unexpected {val if kind != 'str' else 'string'!r}", line)


def is_lit(e): return e["k"] == "str"
def is_plain(e): return e["k"] == "str" and len(e["parts"]) == 1
def hole_names(e): return [v for kind, v in e["parts"] if kind == "hole"]


def sql_template(parts, line):
    """Rewrite "... '{x}' ..." into "... ? ..." plus the ordered list of bound names."""
    parts = list(parts); out = ""; names = []
    for idx, (kind, v) in enumerate(parts):
        if kind == "lit":
            out += v; continue
        nxt = parts[idx + 1][1]
        if out.endswith("'") and nxt.startswith("'") and out.count("'") % 2 == 1:
            out = out[:-1]; parts[idx + 1] = ("lit", nxt[1:])
        elif out.count("'") % 2 == 1:
            raise CompileError("interpolation inside a quoted SQL string cannot be bound safely; "
                               "interpolate the whole value", line)
        out += "?"; names.append(v)
    return out, names


def path_ok(path, roots):
    norm = os.path.normpath(path).replace("\\", "/")
    if norm.startswith("/") or norm == ".." or norm.startswith("../"): return False
    return any(norm == r.rstrip("/") or norm.startswith(r.rstrip("/") + "/") for r in roots)


# ------------------------------------------------------------------ static security analysis
class Checker:
    """Flow-sensitive, interprocedural label analysis plus capability checking.

    Functions are analysed once per combination of argument labels, so no
    annotations are needed: labels are inferred, not declared.
    """
    def __init__(self, prog):
        self.fns = prog["fns"]; self.caps = prog["caps"]
        self.errors, self.notes = set(), set()
        self.done, self.active, self.frames, self.ret = {}, {}, [], 0

    def err(self, line, msg): self.errors.add((line, msg))
    def note(self, line, msg): self.notes.add((line, msg))

    def run(self):
        if "main" not in self.fns: self.err(0, "no 'main' function")
        elif self.fns["main"]["params"]: self.err(self.fns["main"]["line"], "'main' takes no parameters")
        for name, f in self.fns.items():
            self.analyze(name, tuple(0 for _ in f["params"]))

    def analyze(self, name, labels):
        key = (name, labels)
        if key in self.done: return self.done[key]
        if key in self.active:                       # recursion: use current assumption
            self.frames[-1].add(key); return self.active[key]
        self.active[key] = 0; self.frames.append(set())
        f = self.fns[name]
        while True:                                  # fixpoint over the 2-bit lattice
            saved, self.ret = self.ret, 0
            self.block(f["body"], dict(zip(f["params"], labels)))
            r, self.ret = self.ret, saved
            if r == self.active[key]: break
            self.active[key] = r
        deps = self.frames.pop() - {key}; del self.active[key]
        if deps: self.frames[-1] |= deps             # result depends on an unfinished caller
        else: self.done[key] = r
        return r

    def block(self, stmts, env):
        for st in stmts:
            k = st["k"]
            if k == "let":
                env[st["name"]] = self.ex(st["e"], env)
            elif k == "assign":
                l = self.ex(st["e"], env)
                if st["name"] not in env:
                    self.err(st["line"], f"assignment to undeclared variable '{st['name']}'")
                env[st["name"]] = l
            elif k == "if":
                self.ex(st["c"], env)
                a = self.block(st["then"], dict(env)); b = self.block(st["else"], dict(env))
                merged = {v: a[v] | b[v] for v in a if v in b}
                env.clear(); env.update(merged)
            elif k == "while":
                while True:
                    self.ex(st["c"], env)
                    b = self.block(st["body"], dict(env))
                    new = {v: env[v] | b.get(v, 0) for v in env}
                    if new == env: break
                    env.update(new)
            elif k == "return":
                if st["e"] is not None: self.ret |= self.ex(st["e"], env)
            else:
                self.ex(st["e"], env)
        return env

    def var(self, name, line, env):
        if name not in env:
            self.err(line, f"variable '{name}' is not defined on every path to this use"); return 0
        return env[name]

    def holes(self, e, env):
        l = 0
        for name in hole_names(e): l |= self.var(name, e["line"], env)
        return l

    def ex(self, e, env):
        k = e["k"]
        if k in ("int", "bool"): return 0
        if k == "str": return self.holes(e, env)
        if k == "var": return self.var(e["name"], e["line"], env)
        if k == "list":
            l = 0
            for it in e["items"]: l |= self.ex(it, env)
            return l
        if k == "un": return self.ex(e["e"], env)
        if k == "bin": return self.ex(e["l"], env) | self.ex(e["r"], env)
        if k == "idx": return self.ex(e["e"], env) | self.ex(e["i"], env)
        return self.call(e, env)

    def call(self, e, env):
        name, args, line = e["name"], e["args"], e["line"]
        if name in self.fns:
            labels = tuple(self.ex(a, env) for a in args)
            if len(args) != len(self.fns[name]["params"]):
                self.err(line, f"'{name}' expects {len(self.fns[name]['params'])} argument(s)"); return 0
            return self.analyze(name, labels)
        if name not in BUILTINS:
            for a in args: self.ex(a, env)
            self.err(line, f"unknown function '{name}'"); return 0
        argc, cap = BUILTINS[name]
        if len(args) != argc:
            self.err(line, f"'{name}' expects {argc} argument(s)"); return 0
        if cap and cap not in self.caps:
            self.err(line, f"'{name}' needs capability '{cap}', which this module does not declare")
        secret_err = lambda l, what: (l & S) and self.err(
            line, f"secret value flows into {what}; secrets may only be printed (redacted) or hashed")

        if name in ("html", "db.query", "db.exec"):
            if not is_lit(args[0]):
                self.err(line, f"'{name}' requires a literal template so that code and data stay separate")
                self.ex(args[0], env); return T if name == "db.query" else 0
            l = self.holes(args[0], env); n = len(hole_names(args[0]))
            secret_err(l, name + "()")
            if name == "html":
                if n: self.note(line, f"html(): {n} interpolation(s) HTML-escaped by the compiler")
                return 0
            try: sql_template(args[0]["parts"], line)
            except CompileError as ce: self.err(line, ce.msg)
            if n: self.note(line, f"{name}(): {n} interpolation(s) compiled to bound parameters")
            return T if name == "db.query" else 0

        ls = [self.ex(a, env) for a in args]
        if name == "input": return T
        if name == "secret":
            if not is_plain(args[0]): self.err(line, "secret() requires a literal name")
            elif args[0]["parts"][0][1] not in self.caps.get("secrets", []):
                self.err(line, f"secret '{args[0]['parts'][0][1]}' is not listed in 'needs secrets(...)'")
            return S
        if name == "print":
            if ls[0] & S: self.note(line, "print(): secret value is redacted at output")
            return 0
        if name == "respond":
            secret_err(ls[0], "respond()")
            if not (args[0]["k"] == "call" and args[0]["name"] == "html"):
                self.note(line, "respond(): value is HTML-escaped unless it was built by html()")
            return 0
        if name == "expect":
            if not is_plain(args[1]): self.err(line, "expect() requires a literal pattern")
            else:
                try: re.compile(args[1]["parts"][0][1])
                except re.error: self.err(line, "expect(): invalid pattern")
            return ls[0] & ~T
        if name == "hash": return 0
        if name == "len": return ls[0] & S
        if name == "str": return ls[0]
        if name == "int": return ls[0] & ~T
        if name == "push": return ls[0] | ls[1]
        if name in ("fs.read", "fs.write"):
            secret_err(ls[0] | (ls[1] if name == "fs.write" else 0), name + "()")
            if is_plain(args[0]):
                if not path_ok(args[0]["parts"][0][1], self.caps.get(name, [])):
                    self.err(line, f"path '{args[0]['parts'][0][1]}' is outside the roots declared for {name}")
            else:
                self.note(line, f"{name}(): dynamic path is confined to the declared roots at run time")
            return T if name == "fs.read" else 0
        if name == "exec":
            secret_err(ls[1], "exec()")
            if not is_plain(args[0]): self.err(line, "exec() requires a literal program name")
            elif args[0]["parts"][0][1] not in self.caps.get("exec", []):
                self.err(line, f"program '{args[0]['parts'][0][1]}' is not listed in 'needs exec(...)'")
            if ls[1] & T: self.note(line, "exec(): untrusted arguments are passed as argv, never through a shell")
            return T
        if name == "net.send":
            secret_err(ls[0] | ls[1], "net.send()")
            if ls[0] & T: self.err(line, "untrusted value chooses the network destination in net.send()")
            if is_plain(args[0]) and args[0]["parts"][0][1] not in self.caps.get("net", []):
                self.err(line, f"host '{args[0]['parts'][0][1]}' is not listed in 'needs net(...)'")
            return T
        raise AssertionError(name)


# ------------------------------------------------------------------ code generation
class Gen:
    def __init__(self, prog):
        self.prog = prog; self.consts = []; self.cidx = {}

    def const(self, v):
        key = json.dumps(v)
        if key not in self.cidx:
            self.cidx[key] = len(self.consts); self.consts.append(v)
        return self.cidx[key]

    def emit(self, op, a=0, b=0):
        self.code.append([op, a, b]); return len(self.code) - 1

    def run(self):
        return {name: self.fn(f) for name, f in self.prog["fns"].items()}

    def fn(self, f):
        self.code = []; self.slots = {p: i for i, p in enumerate(f["params"])}
        self.stmts(f["body"])
        self.emit("CONST", self.const(None)); self.emit("RET")
        return {"params": len(f["params"]), "nlocals": len(self.slots), "code": self.code}

    def stmts(self, stmts):
        for st in stmts:
            k = st["k"]
            if k in ("let", "assign"):
                self.expr(st["e"])
                self.emit("STORE", self.slots.setdefault(st["name"], len(self.slots)))
            elif k == "if":
                self.expr(st["c"]); j = self.emit("JMPF")
                self.stmts(st["then"])
                if st["else"]:
                    j2 = self.emit("JMP"); self.code[j][1] = len(self.code)
                    self.stmts(st["else"]); self.code[j2][1] = len(self.code)
                else:
                    self.code[j][1] = len(self.code)
            elif k == "while":
                top = len(self.code); self.expr(st["c"]); j = self.emit("JMPF")
                self.stmts(st["body"]); self.emit("JMP", top); self.code[j][1] = len(self.code)
            elif k == "return":
                if st["e"] is None: self.emit("CONST", self.const(None))
                else: self.expr(st["e"])
                self.emit("RET")
            else:
                self.expr(st["e"]); self.emit("POP")

    def expr(self, e):
        k = e["k"]
        if k in ("int", "bool"): self.emit("CONST", self.const(e["v"]))
        elif k == "str":
            if is_plain(e): self.emit("CONST", self.const(e["parts"][0][1])); return
            n = 0
            for kind, v in e["parts"]:
                if kind == "hole": self.emit("LOAD", self.slots[v]); n += 1
                elif v: self.emit("CONST", self.const(v)); n += 1
            self.emit("CONCAT", n)
        elif k == "var": self.emit("LOAD", self.slots[e["name"]])
        elif k == "list":
            for it in e["items"]: self.expr(it)
            self.emit("MKLIST", len(e["items"]))
        elif k == "un":
            self.expr(e["e"]); self.emit("NEG" if e["op"] == "-" else "NOT")
        elif k == "bin":
            if e["op"] in ("&&", "||"):
                self.expr(e["l"])
                if e["op"] == "||": self.emit("NOT")
                j = self.emit("JMPF"); self.expr(e["r"]); j2 = self.emit("JMP")
                self.code[j][1] = len(self.code)
                self.emit("CONST", self.const(e["op"] == "||")); self.code[j2][1] = len(self.code)
            else:
                self.expr(e["l"]); self.expr(e["r"]); self.emit(BINOPS[e["op"]])
        elif k == "idx":
            self.expr(e["e"]); self.expr(e["i"]); self.emit("INDEX")
        else:
            name, args = e["name"], e["args"]
            if name in self.prog["fns"]:
                for a in args: self.expr(a)
                self.emit("CALL", name, len(args))
            elif name == "html":
                self.emit("CONST", self.const([v for kind, v in args[0]["parts"] if kind == "lit"]))
                self.bind(hole_names(args[0])); self.emit("CALLB", name, 2)
            elif name in ("db.query", "db.exec"):
                tpl, names = sql_template(args[0]["parts"], e["line"])
                self.emit("CONST", self.const(tpl)); self.bind(names); self.emit("CALLB", name, 2)
            else:
                for a in args: self.expr(a)
                self.emit("CALLB", name, len(args))

    def bind(self, names):
        for v in names: self.emit("LOAD", self.slots[v])
        self.emit("MKLIST", len(names))


def canon(body): return json.dumps(body, sort_keys=True, separators=(",", ":")).encode()


def compile_source(src, key=None, filename="<source>"):
    """Returns (artifact, notes). Raises CompileError carrying every finding in .findings."""
    prog = Parser(lex(src)).program()
    chk = Checker(prog); chk.run()
    if chk.errors:
        ce = CompileError(f"{len(chk.errors)} security/consistency error(s)")
        ce.findings = sorted(chk.errors); raise ce
    gen = Gen(prog); fns = gen.run()
    notes = sorted(chk.notes)
    body = {
        "magic": MAGIC, "version": VERSION, "module": prog["name"],
        "manifest": {k: sorted(set(v)) for k, v in sorted(prog["caps"].items())},
        "consts": gen.consts, "functions": fns,
        "verdict": {
            "compiler": f"doom-reference/{VERSION}", "source": filename,
            "source_sha256": hashlib.sha256(src.encode()).hexdigest(),
            "checks": ["label-flow (untrusted, secret)", "capability manifest", "definite assignment",
                       "literal-only code templates"],
            "hardening": [{"line": l, "note": m} for l, m in notes],
        },
    }
    art = {"body": body, "seal": hashlib.sha256(canon(body)).hexdigest()}
    if key: art["signature"] = hmac.new(key, canon(body), hashlib.sha256).hexdigest()
    verify(art, key)                                 # the compiler's output must pass the verifier
    return art, notes


# ------------------------------------------------------------------ artifact verifier
def verify(art, key=None, require_signature=False):
    """Independent check of a sealed artifact. Trusts nothing the compiler claims."""
    def bad(msg): raise VerifyError(msg)
    if not isinstance(art, dict) or not isinstance(art.get("body"), dict): bad("not a Doom artifact")
    body = art["body"]; data = canon(body)
    if art.get("seal") != hashlib.sha256(data).hexdigest():
        bad("seal mismatch: artifact was modified after it was built")
    if require_signature:
        if not key: bad("signature required but no build key is configured")
        if "signature" not in art: bad("artifact is unsigned; it did not come from the trusted build")
    if key and "signature" in art or require_signature:
        if not hmac.compare_digest(art["signature"], hmac.new(key, data, hashlib.sha256).hexdigest()):
            bad("signature mismatch: artifact was not produced by the trusted build")
    if body.get("magic") != MAGIC or body.get("version") != VERSION: bad("unsupported artifact version")
    man, consts, fns = body.get("manifest"), body.get("consts"), body.get("functions")
    if not isinstance(man, dict) or not isinstance(consts, list) or not isinstance(fns, dict): bad("malformed body")
    for c, params in man.items():
        if c not in CAPS or not isinstance(params, list) or not all(isinstance(p, str) for p in params):
            bad(f"malformed capability '{c}'")
    for c in consts:
        ok = c is None or type(c) in (bool, int, str) or (
            isinstance(c, list) and all(isinstance(x, str) for x in c))
        if not ok or (type(c) is int and not INT_MIN <= c <= INT_MAX): bad("illegal constant")
    if "main" not in fns or fns["main"].get("params") != 0: bad("missing or malformed 'main'")
    for name, f in fns.items():
        code, np, nl = f.get("code"), f.get("params"), f.get("nlocals")
        if not (isinstance(code, list) and code and type(np) is int and type(nl) is int and 0 <= np <= nl <= 4096):
            bad(f"{name}: malformed function")
        n = len(code)
        for ins in code:
            if not (isinstance(ins, list) and len(ins) == 3 and ins[0] in OPS): bad(f"{name}: illegal instruction")
            op, a, b = ins
            if op in ("CALL", "CALLB"):
                if type(b) is not int or not isinstance(a, str): bad(f"{name}: malformed call")
                if op == "CALL" and (a not in fns or fns[a].get("params") != b): bad(f"{name}: bad call to '{a}'")
                if op == "CALLB":
                    if RUNTIME_ARITY.get(a) != b: bad(f"{name}: bad built-in call '{a}'")
                    cap = BUILTINS[a][1]
                    if cap and cap not in man: bad(f"{name}: uses '{a}' without capability '{cap}'")
            elif type(a) is not int or a < 0: bad(f"{name}: bad operand")
            elif op == "CONST" and a >= len(consts): bad(f"{name}: constant out of range")
            elif op in ("LOAD", "STORE") and a >= nl: bad(f"{name}: local out of range")
            elif op in ("JMP", "JMPF") and a >= n: bad(f"{name}: jump out of range")
            elif op in ("MKLIST", "CONCAT") and a > MAX_ITEMS: bad(f"{name}: operand too large")
        height = {0: 0}; work = [0]                  # stack-height dataflow
        while work:
            pc = work.pop(); h = height[pc]; op, a, b = code[pc]
            need = b if op in ("CALL", "CALLB") else a if op in ("MKLIST", "CONCAT") else POPS[op]
            if h < need: bad(f"{name}: stack underflow at {pc}")
            h2 = h - need + (0 if op in NO_PUSH else 1)
            if op == "RET":
                if h != 1: bad(f"{name}: unbalanced stack at return")
                continue
            if h2 > 1024: bad(f"{name}: stack too deep")
            succ = [a] if op == "JMP" else ([a, pc + 1] if op == "JMPF" else [pc + 1])
            for s in succ:
                if s >= n: bad(f"{name}: execution can fall off the end")
                if s not in height: height[s] = h2; work.append(s)
                elif height[s] != h2: bad(f"{name}: inconsistent stack height at {s}")
    return True


# ------------------------------------------------------------------ runtime
class V:
    """A runtime value with its security label. Labels travel with data."""
    __slots__ = ("v", "l")
    def __init__(self, v, l=0): self.v = v; self.l = l

class Html(str): pass


def deep(x):
    l = x.l
    if isinstance(x.v, tuple):
        for e in x.v: l |= deep(e)
    return l

def text(x, redact=False):
    if redact and x.l & S: return "[REDACTED]"
    v = x.v
    if v is None: return "none"
    if v is True: return "true"
    if v is False: return "false"
    if isinstance(v, tuple): return "[" + ", ".join(text(e, redact) for e in v) + "]"
    return str(v)

def same(a, b):
    if type(a.v) is not type(b.v) and not (isinstance(a.v, str) and isinstance(b.v, str)): return False
    if isinstance(a.v, tuple):
        return len(a.v) == len(b.v) and all(same(x, y) for x, y in zip(a.v, b.v))
    return a.v == b.v


class VM:
    def __init__(self, art, inputs=None, secrets=None, root=".", db=":memory:", fuel=DEFAULT_FUEL, out=None):
        body = art["body"]
        self.fns, self.man = body["functions"], body["manifest"]
        self.consts = [tuple(V(x) for x in c) if isinstance(c, list) else c for c in body["consts"]]
        self.inputs, self.secrets = inputs or {}, secrets or {}
        self.root = os.path.realpath(root); self.fuel = fuel
        self.out = out or (lambda s: print(s)); self.audit = []; self.db_path = db; self._db = None

    def log(self, event, **kw): self.audit.append(dict(event=event, **kw))

    def run(self):
        try:
            self.call("main", [], 0); return 0
        except Trap as t:
            self.log("doomed", reason=str(t)); self.trap = str(t); return 3
        except RecursionError:
            self.trap = "call depth limit exceeded"; self.log("doomed", reason=self.trap); return 3
        except Exception as e:                        # fail closed on anything unexpected
            self.trap = f"internal fault ({type(e).__name__})"; self.log("doomed", reason=self.trap); return 3
        finally:
            if self._db is not None: self._db.close()

    def call(self, name, args, depth):
        if depth > MAX_DEPTH: raise Trap("call depth limit exceeded")
        f = self.fns[name]; code = f["code"]; C = self.consts
        loc = list(args) + [None] * (f["nlocals"] - len(args)); st = []; pc = 0
        while True:
            self.fuel -= 1
            if self.fuel < 0: raise Trap("instruction budget exhausted")
            op, a, b = code[pc]; pc += 1
            if op == "CONST": st.append(V(C[a]))
            elif op == "LOAD":
                if loc[a] is None: raise Trap("read of an uninitialised variable")
                st.append(loc[a])
            elif op == "STORE": loc[a] = st.pop()
            elif op == "POP": st.pop()
            elif op in ARITH:
                y = st.pop(); x = st.pop(); st.append(self.arith(op, x, y))
            elif op in CMP:
                y = st.pop(); x = st.pop(); l = deep(x) | deep(y)
                if op == "EQ": r = same(x, y)
                elif op == "NE": r = not same(x, y)
                else:
                    if type(x.v) is not int or type(y.v) is not int: raise Trap("ordering needs integers")
                    r = {"LT": x.v < y.v, "LE": x.v <= y.v, "GT": x.v > y.v, "GE": x.v >= y.v}[op]
                st.append(V(r, l))
            elif op == "NOT":
                x = st.pop()
                if type(x.v) is not bool: raise Trap("'!' needs a boolean")
                st.append(V(not x.v, x.l))
            elif op == "NEG":
                x = st.pop()
                if type(x.v) is not int: raise Trap("'-' needs an integer")
                st.append(V(self.rng(-x.v), x.l))
            elif op == "JMP": pc = a
            elif op == "JMPF":
                x = st.pop()
                if type(x.v) is not bool: raise Trap("condition is not a boolean")
                if not x.v: pc = a
            elif op in ("CALL", "CALLB"):
                args2 = st[len(st) - b:]; del st[len(st) - b:]
                st.append(self.call(a, args2, depth + 1) if op == "CALL" else self.builtin(a, args2))
            elif op == "RET": return st.pop()
            elif op == "MKLIST":
                items = tuple(st[len(st) - a:]); del st[len(st) - a:]
                st.append(V(items))
            elif op == "INDEX":
                i = st.pop(); l = st.pop()
                if not isinstance(l.v, tuple) or type(i.v) is not int: raise Trap("indexing needs a list and an integer")
                if not 0 <= i.v < len(l.v): raise Trap(f"index {i.v} out of bounds for list of length {len(l.v)}")
                e = l.v[i.v]; st.append(V(e.v, e.l | l.l | i.l))
            elif op == "CONCAT":
                parts = st[len(st) - a:]; del st[len(st) - a:]; lab = 0
                for p in parts: lab |= deep(p)
                s = "".join(text(p) for p in parts)
                if len(s) > MAX_TEXT: raise Trap("string size limit exceeded")
                st.append(V(s, lab))

    def rng(self, n):
        if not INT_MIN <= n <= INT_MAX: raise Trap("integer overflow")
        return n

    def arith(self, op, x, y):
        l = x.l | y.l
        if op == "ADD" and isinstance(x.v, str) and isinstance(y.v, str):
            if len(x.v) + len(y.v) > MAX_TEXT: raise Trap("string size limit exceeded")
            return V(str(x.v) + str(y.v), l)
        if type(x.v) is not int or type(y.v) is not int: raise Trap("arithmetic needs integers")
        if op in ("DIV", "MOD") and y.v == 0: raise Trap("division by zero")
        r = {"ADD": lambda: x.v + y.v, "SUB": lambda: x.v - y.v, "MUL": lambda: x.v * y.v,
             "DIV": lambda: x.v // y.v, "MOD": lambda: x.v % y.v}[op]()
        return V(self.rng(r), l)

    # ---- built-ins: every effect goes through here, behind the manifest
    def need(self, cap, param=None):
        if cap not in self.man: raise Trap(f"capability '{cap}' was not granted")
        if param is not None and param not in self.man[cap]:
            raise Trap(f"'{param}' is not allowed by capability '{cap}'")

    def want(self, x, typ, what):
        if typ is str and isinstance(x.v, str): return x.v
        if type(x.v) is not typ: raise Trap(f"{what} has the wrong type")
        return x.v

    def no_secret(self, x, sink):
        if deep(x) & S: raise Trap(f"secret value reached {sink}")

    def clean_code(self, x, sink):
        if deep(x) != 0: raise Trap(f"non-constant value used as code in {sink}")

    def path(self, cap, x):
        self.need(cap); self.no_secret(x, cap)
        p = self.want(x, str, "path")
        full = os.path.realpath(os.path.join(self.root, p))
        for r in self.man[cap]:
            base = os.path.realpath(os.path.join(self.root, r))
            if full == base or full.startswith(base + os.sep):
                self.log(cap, path=os.path.relpath(full, self.root)); return full
        raise Trap(f"path escapes the roots granted to {cap}")

    def db(self):
        if self._db is None: self._db = sqlite3.connect(self.db_path)
        return self._db

    def builtin(self, name, a):
        if name == "input":
            key = self.want(a[0], str, "input name")
            return V(str(self.inputs.get(key, "")), T)
        if name == "secret":
            key = self.want(a[0], str, "secret name"); self.need("secrets", key)
            if key not in self.secrets: raise Trap(f"secret '{key}' is not provisioned")
            self.log("secret.read", name=key); return V(self.secrets[key], S)
        if name == "print":
            if deep(a[0]) & S: self.log("redacted", sink="print")
            self.out(text(a[0], redact=True)); return V(None)
        if name == "respond":
            self.no_secret(a[0], "respond()")
            if isinstance(a[0].v, Html): self.out(str(a[0].v))
            else:
                self.log("escaped", sink="respond"); self.out(_html.escape(text(a[0]), quote=True))
            return V(None)
        if name == "html":
            self.clean_code(a[0], "html()"); parts = a[0].v; vals = a[1].v
            if not isinstance(parts, tuple) or not isinstance(vals, tuple) or len(parts) != len(vals) + 1:
                raise Trap("malformed html template")
            out = [str(parts[0].v)]
            for p, v in zip(parts[1:], vals):
                self.no_secret(v, "html()")
                out.append(str(v.v) if isinstance(v.v, Html) else _html.escape(text(v), quote=True))
                out.append(str(p.v))
            return V(Html("".join(out)))
        if name == "expect":
            self.clean_code(a[1], "expect()")
            s = self.want(a[0], str, "expect() value")
            if len(s) > 4096 or not re.fullmatch(self.want(a[1], str, "pattern"), s):
                raise Trap("input failed validation")
            return V(str(s), a[0].l & ~T)
        if name == "hash":
            return V(hashlib.sha256(text(a[0]).encode()).hexdigest())
        if name == "len":
            if not isinstance(a[0].v, (str, tuple)): raise Trap("len() needs a string or list")
            return V(len(a[0].v), deep(a[0]) & S)
        if name == "str": return V(text(a[0]), deep(a[0]))
        if name == "int":
            if type(a[0].v) is int: return a[0]
            s = self.want(a[0], str, "int() value")
            if not re.fullmatch(r"-?[0-9]{1,19}", s): raise Trap("input is not an integer")
            return V(self.rng(int(s)), a[0].l & ~T)
        if name == "push":
            if not isinstance(a[0].v, tuple): raise Trap("push() needs a list")
            if len(a[0].v) >= MAX_ITEMS: raise Trap("list size limit exceeded")
            return V(a[0].v + (a[1],), a[0].l)
        if name in ("db.query", "db.exec"):
            self.need("db"); self.clean_code(a[0], name + "()")
            sql = self.want(a[0], str, "SQL template"); params = []
            if not isinstance(a[1].v, tuple): raise Trap("malformed SQL parameters")
            for p in a[1].v:
                self.no_secret(p, name + "()")
                if isinstance(p.v, str): params.append(str(p.v))
                elif type(p.v) in (int, bool): params.append(int(p.v))
                else: raise Trap("SQL parameters must be strings or integers")
            self.log(name, sql=sql, bound=len(params))
            try:
                cur = self.db().execute(sql, params)
                if name == "db.exec":
                    self.db().commit(); return V(cur.rowcount)
                rows = cur.fetchmany(MAX_ITEMS)
            except (sqlite3.Error, sqlite3.Warning) as e:
                raise Trap(f"database rejected the statement ({type(e).__name__})")
            conv = lambda c: V(c if type(c) is int else ("" if c is None else str(c)), T)
            return V(tuple(V(tuple(conv(c) for c in r), T) for r in rows), T)
        if name == "fs.read":
            full = self.path("fs.read", a[0])
            try:
                with open(full, "r", encoding="utf-8", errors="replace") as fh: data = fh.read(MAX_TEXT + 1)
            except OSError: raise Trap("file could not be read")
            if len(data) > MAX_TEXT: raise Trap("file exceeds the read limit")
            return V(data, T)
        if name == "fs.write":
            self.no_secret(a[1], "fs.write()"); full = self.path("fs.write", a[0])
            try:
                with open(full, "w", encoding="utf-8") as fh: fh.write(text(a[1]))
            except OSError: raise Trap("file could not be written")
            return V(None)
        if name == "exec":
            self.clean_code(a[0], "exec()"); prog = self.want(a[0], str, "program"); self.need("exec", prog)
            if not isinstance(a[1].v, tuple): raise Trap("exec() needs a list of arguments")
            argv = [prog]
            for x in a[1].v:
                self.no_secret(x, "exec()"); s = text(x)
                if deep(x) & T and s.startswith("-"): raise Trap("untrusted argument looks like an option")
                argv.append(s)
            self.log("exec", argv0=prog, args=len(argv) - 1)
            try:
                r = subprocess.run(argv, capture_output=True, text=True, timeout=5, shell=False,
                                   env={"PATH": "/usr/bin:/bin"}, stdin=subprocess.DEVNULL)
            except (OSError, subprocess.SubprocessError): raise Trap("program could not be run")
            return V(r.stdout[:MAX_TEXT], T)
        if name == "net.send":
            if deep(a[0]) & T: raise Trap("untrusted value chose the network destination")
            host = self.want(a[0], str, "host"); self.need("net", host); self.no_secret(a[1], "net.send()")
            self.log("net.send", host=host, bytes=len(text(a[1])), note="simulated in the prototype")
            return V("ok", T)
        raise Trap(f"unknown built-in '{name}'")


# ------------------------------------------------------------------ command line
def load(path):
    with open(path, "r", encoding="utf-8") as fh: return json.load(fh)

def build_key():
    k = os.environ.get("DOOM_BUILD_KEY"); return k.encode() if k else None

def main(argv=None):
    ap = argparse.ArgumentParser(prog="doom", description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build", help="compile source to a sealed artifact"); b.add_argument("source"); b.add_argument("-o", "--out")
    v = sub.add_parser("judge", help="verify a sealed artifact"); v.add_argument("artifact"); v.add_argument("--require-signature", action="store_true")
    d = sub.add_parser("inspect", help="show manifest, verdict and bytecode"); d.add_argument("artifact")
    r = sub.add_parser("run", help="verify, then run a sealed artifact"); r.add_argument("artifact")
    r.add_argument("--input", action="append", default=[], metavar="NAME=VALUE")
    r.add_argument("--root", default="."); r.add_argument("--db", default=":memory:")
    r.add_argument("--fuel", type=int, default=DEFAULT_FUEL); r.add_argument("--audit", action="store_true")
    r.add_argument("--require-signature", action="store_true")
    a = ap.parse_args(argv)

    if a.cmd == "build":
        with open(a.source, "r", encoding="utf-8") as fh: src = fh.read()
        try: art, notes = compile_source(src, build_key(), os.path.basename(a.source))
        except CompileError as e:
            for line, msg in getattr(e, "findings", [(e.line, e.msg)]):
                print(f"{a.source}:{line}: error: {msg}", file=sys.stderr)
            print("build refused: no artifact was produced", file=sys.stderr); return 1
        out = a.out or os.path.splitext(a.source)[0] + ".doomed"
        with open(out, "w", encoding="utf-8") as fh: json.dump(art, fh)
        for line, msg in notes: print(f"{a.source}:{line}: hardened: {msg}")
        caps = ", ".join(f"{k}({', '.join(p)})" if p else k for k, p in art["body"]["manifest"].items()) or "none"
        print(f"built {out}  seal={art['seal'][:16]}  signed={'yes' if 'signature' in art else 'no'}  capabilities: {caps}")
        return 0

    if a.artifact.endswith(".doom"):
        print("refused: only sealed artifacts can be verified or run; build the source first", file=sys.stderr); return 2
    try:
        art = load(a.artifact)
        verify(art, build_key(), getattr(a, "require_signature", False))
    except (VerifyError, ValueError, OSError) as e:
        print(f"judgment failed: {e}", file=sys.stderr); return 2
    if a.cmd == "judge":
        print(f"ok: {a.artifact} seal and bytecode judged sound"); return 0
    if a.cmd == "inspect":
        body = art["body"]
        print(json.dumps({"module": body["module"], "manifest": body["manifest"], "verdict": body["verdict"]}, indent=2))
        for name, f in body["functions"].items():
            print(f"\nfn {name} (params={f['params']}, locals={f['nlocals']})")
            for i, (op, x, y) in enumerate(f["code"]):
                arg = ""
                if op == "CONST": arg = json.dumps(body["consts"][x])
                elif op in ("CALL", "CALLB"): arg = f"{x} /{y}"
                elif OPS[op] is None or op in ("LOAD", "STORE", "JMP", "JMPF"): arg = str(x)
                print(f"  {i:4d}  {op:<7}{arg}")
        return 0
    inputs = dict(kv.split("=", 1) for kv in a.input if "=" in kv)
    secrets = {k[len("DOOM_SECRET_"):]: val for k, val in os.environ.items() if k.startswith("DOOM_SECRET_")}
    vm = VM(art, inputs, secrets, a.root, a.db, a.fuel)
    code = vm.run()
    if code: print(f"DOOMED: {vm.trap} (execution stopped, fail-closed)", file=sys.stderr)
    if a.audit:
        for ev in vm.audit: print("audit " + json.dumps(ev), file=sys.stderr)
    return code


if __name__ == "__main__":
    sys.exit(main())
