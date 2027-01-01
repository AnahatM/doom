#!/usr/bin/env python3
"""Finds the checks in Rust source and gives each a switch. weaken.py uses this.

A check is weakened by text that is put around it, so that all of them fit into one program: `weak(7)` is true only if check 7 is
the one that is missing. The rules only look at words and brackets. What does not compile afterwards is left out by weaken.py.
"""
import re

WORDS = re.compile(r"""
    (?P<space>\s+|//[^\n]*|/\*.*?\*/)
  | (?P<text>b?r(?P<hashes>\#*)".*?"(?P=hashes)|b?"(?:\\.|[^"\\])*"|b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[^}]*\}|.)|[^'\\])')
  | (?P<life>'[A-Za-z_]\w*)
  | (?P<name>[A-Za-z_]\w*!?(?!=))
  | (?P<name2>[A-Za-z_]\w*)
  | (?P<number>\d[\w]*(?:\.\d[\w]*)?)
  | (?P<sign>\.\.=|\.\.\.|<<=|>>=|\|\||&&|=>|->|::|\.\.|[<>=!+\-*/%^&|]=|.)
""", re.X | re.S)
OPEN, CLOSE = {"(": ")", "[": "]", "{": "}"}, {")", "]", "}"}
# What says no.
NO = re.compile(r"^(Err|refuse|fail|refused)\b\(?|^(false|None|Ok\(false\)|Ok\(None\))$")
# Calls that write, count or build something. Whether they are missing is no question of a check.
WORK = re.compile(r"^(code|write\w*|form|buf|gen|page|out|s|stmt|file|text|take|sign|random|password|paid|done|source|literal|chars|class|range|kind|string|clock|told"
                  r"|self\.(expr|block|put|push|say|tell|buf|piece|all|line)|write_\w+)\b[.(:]")

class Source:
    def __init__(self, text):
        self.text, self.words = text, []
        for m in WORDS.finditer(text):
            if m.lastgroup != "space" and not m.group("space"): self.words.append((m.group(), m.start(), m.end()))
        self.pair, waiting = {}, []
        for i, (w, _, _) in enumerate(self.words):
            if w in OPEN: waiting.append(i)
            elif w in CLOSE and waiting: j = waiting.pop(); self.pair[i], self.pair[j] = j, i

    def at(self, i): return self.words[i][0] if 0 <= i < len(self.words) else ""
    def part(self, a, b): return self.text[self.words[a][1]:self.words[b - 1][2]] if b > a else ""
    def line(self, i): return self.text.count("\n", 0, self.words[i][1]) + 1

    def split(self, a, b, sign):
        """The parts of these words between a sign that stands in no bracket."""
        parts, start, i = [], a, a
        while i < b:
            if self.at(i) in OPEN: i = self.pair.get(i, b); continue_at = i + 1
            elif self.at(i) == sign: parts.append((start, i)); start = continue_at = i + 1
            else: continue_at = i + 1
            i = continue_at
        return parts + [(start, b)]

    def until(self, i, end, signs):
        """The first of these signs that stands in no bracket."""
        while i < end and self.at(i) not in signs:
            i = self.pair.get(i, end) + 1 if self.at(i) in OPEN else i + 1
        return i

    def tests(self):
        """The words that belong to tests, to macros, or to functions that run while compiling."""
        out = []
        for i in range(len(self.words)):
            test = [self.at(i + k) for k in range(6)] == ["#", "[", "cfg", "(", "test", ")"]
            if test or self.at(i) == "macro_rules!" or (self.at(i) == "const" and self.at(i + 1) == "fn"):
                k = self.until(i + 7 if test else i, len(self.words), {"{", ";"})
                out.append((i, self.pair.get(k, k)))
        return out

def checks(text, labels, turns=False):
    """The checks of one file: (kind, line, what stands there, where to put which text). `labels` says that the file has rules about
    labels or routes, where a finding is a check and `|` adds a label, and `turns` that each early return can turn somebody away."""
    s = Source(text); found = []; skip = s.tests(); n = len(s.words)
    # The bars around what a closure is given are no labels.
    bars = set()
    for i in range(n):
        if s.at(i) == "|" and i not in bars and s.at(i - 1) in ("(", ",", "=", "move", "{", ";", "=>", "return", "&&", "||", "[", "else", "mut", "&"):
            k = i + 1
            while k < n and s.at(k) != "|": k = s.pair.get(k, k) + 1 if s.at(k) in OPEN else k + 1
            bars |= {i, k}
    hidden = [False] * n
    for a, b in skip:
        for i in range(a, min(b + 1, n)): hidden[i] = True
    def add(kind, a, b, before, after, why=None):
        if not hidden[a]: found.append((kind, s.line(a), " ".join((why or s.part(a, b)).split())[:160], [(s.words[a][1], before), (s.words[b - 1][2], after)]))
    def says_no(a, b): return bool(NO.match(s.part(a, b)))
    def refuses(k):
        """The last statement of a block that says no, or nothing."""
        end = s.pair.get(k, k); a = k + 1; last = None
        while a < end:
            b = s.until(a, end, {";"}); last = (a, b); a = b + 1
        if last and s.at(last[0]) == "return" and (turns or says_no(last[0] + 1, last[1])): return last
    def finding(a, b):
        return re.match(r"^(self|a|self\.a|r|report)\.(report\.)?(error|refuse|refused|flaw|wrong)\(", s.part(a, b))

    # Functions, with the last expression of those that answer yes or no.
    for i in range(n):
        if s.at(i) != "fn" or hidden[i]: continue
        k = s.until(i, n, {"{", ";"})
        if s.at(k) != "{": continue
        arrow = [j for j in range(i, k) if s.at(j) == "->"]
        if arrow and s.at(arrow[-1] + 1) == "bool" and arrow[-1] + 2 in (k, s.until(arrow[-1], k, {"where"})):
            a, end = k + 1, s.pair[k]
            while True:
                b = s.until(a, end, {";"})
                if b >= end: break
                a = b + 1
            while a < end and s.at(a) in ("if", "for", "while", "loop", "match", "let"):
                b = s.until(a, end, {"{"}); b = s.pair.get(b, end) + 1
                while s.at(b) == "else": b = s.pair.get(s.until(b, end, {"{"}), end) + 1
                if b >= end: a = end
                a = b
            if s.at(a) == "|": continue
            # `&&` binds closer than `||`, so what stands between two `||` is taken apart by itself.
            some = s.split(a, end, "||")
            for x, y in some:
                every = s.split(x, y, "&&")
                change = " || {W})" if len(every) > 1 else " && !{W})"
                if len(every) + len(some) == 2: continue
                for x, y in every:
                    if y > x: add("operand", x, y, "((", ")" + change)

    for i in range(n):
        w = s.at(i)
        if hidden[i]: continue
        # A refusal in an if: all of it, or one operand of `||`.
        if w == "if" and s.at(i - 1) not in ("=>",):
            k = s.until(i + 1, n, {"{", "=>"})
            if s.at(k) == "{":
                last = refuses(k)
                has_let = any(s.at(j) == "let" for j in range(i, k))
                if last:
                    parts = [] if has_let else s.split(i + 1, k, "||")
                    if len(parts) > 1:
                        for a, b in parts: add("operand", a, b, "((", ") && !{W})")
                    else: add("refusal" if says_no(last[0] + 1, last[1]) else "turn", last[0], min(last[1] + 1, s.pair[k]), "if !{W} {{ ", " }}", s.part(i, k) + " { " + s.part(*last) + " }")
        # A guard of a match.
        if w == "if":
            k = s.until(i + 1, n, {"{", "=>"})
            if s.at(k) == "=>" and not any(s.at(j) == "let" for j in range(i, k)):
                end = s.until(k + 1, n, {",", "}"}); a = k + 1 + (s.at(k + 1) == "return")
                if says_no(a, end) or (s.at(k + 1) == "{" and refuses(k + 1)): add("guard", i + 1, k, "((", ") && !{W})")
        # A refusal that is the value of an arm, a branch or a function.
        if w in ("Err", "refuse") and s.at(i + 1) == "(":
            b = s.pair.get(i + 1, i) + 1
            if s.at(b) in ("}", ",") and s.at(i - 1) in ("{", ";", "=>", "}"):
                add("answer", i, b, "if {W} {{ Ok(Default::default()) }} else {{ ", " }}")
            elif s.at(i - 1) == "return" and s.at(i - 2) == "=>" and s.at(b) == ",":
                add("answer", i - 1, b, "if !{W} {{ ", " }}")
        # A statement that is only a call which can say no, and a finding.
        if w in ("{", "}", ";") and i + 1 < n:
            a = i + 1
            if re.match(r"[A-Za-z_]", s.at(a)) and s.at(a) not in ("let", "return", "if", "for", "while", "match", "loop", "fn", "pub", "use", "const", "static", "struct", "enum", "impl", "mod", "type", "else", "unsafe", "break", "continue", "trait", "where", "async", "extern"):
                b = s.until(a, n, {";", "}", ",", "=>"})
                if s.at(b) == ";" and s.at(b - 1) == "?" and s.at(b - 2) == ")" and not WORK.match(s.part(a, b)) and not any(s.at(j) == "=" for j in range(a, b)): add("call", a, b + 1, "if !{W} {{ ", " }}")
                elif s.at(b) == ";" and labels and finding(a, b): add("finding", a, b + 1, "if !{W} {{ ", " }}")
                elif s.at(b) == ";" and labels and any(s.at(j) == "|=" for j in range(a, b)): add("label", a, b + 1, "if !{W} {{ ", " }}")
        if w == "=>" and labels:
            a = i + 1; b = s.until(a, n, {",", "}", ";"})
            if finding(a, b): add("finding", a, b, "if !{W} {{ ", " }}")
        # Labels that come together.
        if w == "." and s.at(i + 1) in ("join", "only") and s.at(i + 2) == "(":
            a, b = i + 3, s.pair.get(i + 2, i + 3)
            if b > a and not s.at(a).startswith(('"', "&")): add("label", a, b, "if {W} {{ {NONE} }} else {{ ", " }}", s.part(max(0, i - 3), b + 1))
        if w == "|" and labels and i not in bars and re.match(r"[\w)\]]", s.at(i - 1)[-1:]) and re.match(r"[A-Za-z(]", s.at(i + 1)):
            b = i + 2
            if s.at(i + 1) == "(": b = s.pair.get(i + 1, i + 1) + 1
            while s.at(b) in (".", "::", "("): b = s.pair.get(b, b) + 1 if s.at(b) == "(" else b + 2
            # `A::X | A::Y` is a pattern. Labels have short names.
            if s.at(b) not in ("=>", "if", "|") and s.at(i - 2) != "::" and "::" not in s.part(i + 1, b): add("label", i + 1, b, "(if {W} {{ 0 }} else {{ ", " }})", s.part(max(0, i - 1), b))
        # Who may be chosen, and a limit that is laid over a number.
        if w == "." and s.at(i + 1) == "filter" and s.at(i + 2) == "(":
            a, b = i + 3, s.pair.get(i + 2, i + 3); k = a + 1
            if s.at(a) == "|":
                while k < b and s.at(k) != "|": k += 1
                if s.at(k + 1) != "{" and k + 1 < b: add("filter", k + 1, b, "((", ") || {W})")
        if w == "." and s.at(i + 1) == "min" and s.at(i + 2) == "(" and re.fullmatch(r"(\w+::)*[A-Z][A-Z_0-9]+( as \w+)?", s.part(i + 3, s.pair.get(i + 2, i + 3))):
            add("limit", i + 3, s.pair[i + 2], "if {W} {{ Default::default() }} else {{ ", " }}", s.part(max(0, i - 3), s.pair[i + 2] + 1))
    seen, out = set(), []
    for c in found:
        if (c[0], c[3][0][0], c[3][1][0]) not in seen: seen.add((c[0], c[3][0][0], c[3][1][0])); out.append(c)
    return out

def with_switches(text, some, weak, none):
    """The text with these checks switched: pairs of a number and a check."""
    puts = []
    for n, (_, _, _, ((a, before), (b, after))) in some:
        fill = lambda t: t.replace("{W}", f"{weak}({n})").replace("{NONE}", none).replace("{{", "{").replace("}}", "}")
        # What ends here comes before what begins here, and the outer one of two that begin together comes first.
        puts += [(a, 1, -(b - a), f"/*{n}<*/" + fill(before)), (b, 0, b - a, fill(after) + f"/*{n}>*/")]
    for at, _, _, put in sorted(puts, key=lambda p: p[:3], reverse=True): text = text[:at] + put + text[at:]
    return text
