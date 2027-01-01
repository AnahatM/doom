#!/usr/bin/env python3
"""Random programs that hold secrets. fuzz.py runs each of them twice, with other secrets.

    python3 conformance/secret_programs.py SEED        shows one of them

They calculate, decide, repeat, print, answer and send. Mostly they use a secret only where the compiler
allows it, and sometimes anywhere, so that a gap in the compiler shows as well.
"""
import random, sys

class Writer:
    def __init__(self, r):
        self.r, self.lines, self.made = r, [], 0
        # Variables by type: what anyone may know, and what may hold a secret.
        self.open = {"Int": ["i", "u"], "Str": ["w", "x"], "Bool": ["b"], "List": ["l"]}
        self.hidden = {"Int": ["n"], "Str": ["k", "p"], "Bool": ["g"], "List": ["h"]}

    def name(self):
        self.made += 1
        return f"v{self.made}"

    def held(self, one, other, secret):
        """`one` holds what anyone may know, and `other` a secret."""
        return self.r.choice([one] + [other] * (2 * secret))

    def value(self, t, secret, d=0):
        """An expression of type t. It holds no secret unless `secret`, with a few mistakes."""
        r = self.r
        if r.random() < .004: secret = True
        e = lambda t: self.value(t, secret, d + 1)
        if d > 2 or r.random() < .4: return r.choice(self.open[t] + self.hidden[t] * (2 * secret))
        # The functions on texts and lists take no secret at all.
        part = lambda t: self.value(t, False, d + 1)
        choice = lambda: f"(if {part('Bool')} {{ {e(t)} }} else {{ {e(t)} }})"
        name = self.name()
        if t == "Int":
            number = lambda: self.value("Int", False, d + 1)
            return r.choice([lambda: str(r.randint(0, 130)), lambda: f"({number()} {r.choice('+-*')} {number()})", lambda: f"({number()} / {r.randint(2, 9)})",
                lambda: f"len({e('Str')})", lambda: f"len({r.choice(self.open['List'])})",
                lambda: f"len(text.split({part('Str')}, \"a\"))", lambda: f"len(list.reverse({part('List')}))", choice,
                # Whether there is a value, and which variant it is, may be known.
                lambda: f"(match {self.held('o', 'q', secret)} {{ some({name}) => 1, none => 2 }})",
                lambda: f"(match {self.held('e', 'f', secret)} {{ Nothing => 1, Held({name}, _) => 2 }})"])()
        if t == "Str":
            return r.choice([lambda: '"' + r.choice(["a", "b", "x", "", "12345"]) + '"', lambda: f"({e('Str')} + {e('Str')})", lambda: f"str({e('Int')})",
                lambda: f"text.{r.choice(['trim', 'lower', 'upper'])}({part('Str')})", lambda: f"text.replace({part('Str')}, \"a\", {part('Str')})",
                lambda: f"text.join({part('List')}, {part('Str')})", choice,
                lambda: f"({self.held('o', 'q', secret)} ?? {e('Str')})",
                lambda: f"(match {self.held('e', 'f', secret)} {{ Held(_, {name}) => {name}, Nothing => {e('Str')} }})",
                lambda: '"{%s.a}/{%s.a}"' % (self.held("r", "t", secret), self.held("r", "t", secret)),
                # A contract asks about the number and never about the text, which may be secret.
                lambda: f"kept({part('Int')}, {e('Str')})",
                lambda: '"' + "-{%s}" % r.choice(self.open["Str"] + self.hidden["Str"] * secret) + '"'])()
        if t == "List":
            return r.choice([lambda: f"push({r.choice(self.open['List'] + self.hidden['List'] * secret)}, {e('Str')})", lambda: f"[{e('Str')}, {e('Str')}]",
                lambda: f"text.split({part('Str')}, \"b\")", lambda: f"list.sort({part('List')})", choice,
                lambda: f"[{name} + {e('Str')} for {name} in {self.held(r.choice(self.open['List']), 'h', secret)}]",
                lambda: f"[{e('Str')} for {name} in {r.choice(self.open['List'])} if {name} != \"a\" && {part('Bool')}]"])()
        logic = lambda: self.value("Bool", False, d + 1)
        return r.choice([lambda: f"({e('Int')} {r.choice(['<', '<=', '>', '>=', '==', '!='])} {e('Int')})", lambda: f"({e('Str')} {r.choice(['==', '!='])} {e('Str')})",
            lambda: f"(!{e('Bool')})", lambda: self.each(d), lambda: f"({logic()} {r.choice(['&&', '||'])} {logic()})"])()

    def each(self, d):
        """A question about all items of a list. Each item decides whether the next one is asked about."""
        r, item = self.r, self.name()
        over = r.choice(self.open["List"] + self.hidden["List"] * (r.random() < .05))
        self.open["Str"].append(item)
        cond = f"{item} {r.choice(['==', '!='])} {self.value('Str', False, d + 1)}"
        self.open["Str"].remove(item)
        return f"({r.choice(['all', 'any'])} {item} in {over}: {cond})"

    def statement(self, pad, depth):
        r, out = self.r, self.lines
        k, secret = r.random(), r.random() < .4
        t = r.choice(["Int", "Str", "Bool", "List"])
        if k < .04 and not depth:
            name = self.name()
            out.append(f"{pad}let {name} = {self.held('o', 'q', secret)} else {{ return }}")
            (self.hidden if secret else self.open)["Str"].append(name)
        elif k < .25 and not depth:
            value, name = self.value(t, secret), self.name()
            out.append(f"{pad}let {name} = {value}")
            (self.hidden if secret else self.open)[t].append(name)
        elif k < .45: out.append(f"{pad}{r.choice((self.hidden if secret else self.open)[t])} = {self.value(t, secret)}")
        elif k < .6: out.append(f"{pad}print({self.value(t, True)})")
        elif k < .7: out.append(f"{pad}respond({self.value(r.choice(['Int', 'Str', 'Bool']), False)})")
        elif k < .76: out.append(f'{pad}net.send("a.example", {self.value("Str", False)})')
        elif k < .8: out.append(f"{pad}check {self.value('Bool', False)} || len(l) >= 0")
        elif k < .92 and depth < 3:
            out.append(f"{pad}if {self.value('Bool', False)} {{")
            for _ in range(r.randint(1, 3)): self.statement(pad + "    ", depth + 1)
            if r.random() < .5:
                out.append(pad + "} else {")
                for _ in range(r.randint(1, 2)): self.statement(pad + "    ", depth + 1)
            out.append(pad + "}")
        elif depth < 2:
            c = self.name()
            out.append(f"{pad}let {c} = 0")
            out.append(f"{pad}while {c} < {self.value('Int', False, 2)} && {c} < 20")
            if r.random() < .5: out.append(f"{pad}    invariant {self.value('Bool', False, 1)} || {c} >= 0")
            if r.random() < .5: out.append(f"{pad}    decreases 20 - {c}")
            out.append(pad + "{")
            self.statement(pad + "    ", depth + 1)
            if r.random() < .5:
                out.append(f"{pad}    if {self.value('Bool', False)} {{ {r.choice(['break', 'continue'])} }}")
                self.statement(pad + "    ", depth + 1)
            out.append(pad + "}")
        else: out.append(f"{pad}for y in {r.choice(self.open['List'] + self.hidden['List'])} {{ print(y) }}")

def program(r):
    w = Writer(r)
    for _ in range(r.randint(4, 14)): w.statement("    ", 0)
    first = ['let k = secret("K")', 'let p = input("password")', "let n = len(k)", 'let g = k == "a"', "let h = [k]", "let i = 0", 'let u = len(input("x"))', 'let w = "w"', 'let x = input("x")', "let b = false", 'let l = [""]',
        'let o = some("o")', "let q = some(k)", 'let e = E.Held(1, "e")', "let f = E.Held(2, k)", 'let r = R { a: "r" }', "let t = R { a: k }"]
    last = ['net.send("a.example", w)', "print(l)", "respond(b)", "print([n, i, u])", "print([k, p])", "print([g, b])", "print(h)"]
    lines = ["    " + s for s in first] + w.lines + ["    " + s for s in last]
    return 'module r\nneeds secrets("K"), net("a.example")\nenum E { Nothing, Held(Int, Str) }\nstruct R { a: Str }\nstruct Kept { n: Int, s: Str }\n    keeps n != 77\nfn kept(n: Int, s: Str) -> Str\n    requires n > -200\n{\n    return Kept { n: n, s: s }.s\n}\nfn main() {\n' + "\n".join(lines) + "\n}\n"

if __name__ == "__main__": print(program(random.Random(int(sys.argv[1]))))
