"""The two pages that are looked things up in: the built-in functions, and the error codes.

Names, forms and what a function does come from crates/doom-cli/src/lsp/names.rs, where the editors have them from. The
capability comes from crates/doom-code/src/builtin.rs, the section from the tables of SPEC.md, and the recipes from the
programs of the cookbook. Only the rule about labels is written by hand, in functions.json.
"""
import difflib, html, json, re, sys
from common import read, slug
from icons import icon

NAMES, BUILTINS, RULES = SOURCES = ("crates/doom-cli/src/lsp/names.rs", "crates/doom-code/src/builtin.rs", "site/functions.json")

# What a code is about. Every code stands in exactly one line.
SUBJECTS = {
    "Syntax and types": "B001 B002 B003 B004 B005 B040 R004 R005",
    "Permissions": "B010 B011 B013 J006 J008 R020 R021",
    "Injection": "B020 B021 B022 R031 R033 R034",
    "Secrets and passwords": "B030 B032 B033 B034 B036 B041 R030 R035 R036 R038",
    "Records of others": "B035 B042 B045 R037 R041 R044",
    "Requests": "B012 B031 R032",
    "Contracts": "B043 B044 R042 R043",
    "Values and limits": "R001 R002 R003 R010 R011 R012 R040",
    "Signing and deployment": "B014 B015 J001 J002 J003 J004 J005 J007 J009 J010 J011 J012",
    "Trouble outside": "B046 R046 R050 R099",
}
CODES = {code: subject for subject, codes in SUBJECTS.items() for code in codes.split()}
PHASES = {"B": ("Build errors", "build-errors", "Build", "<code>doom build</code> found a flaw or a mistake, and wrote no artifact. Exit code 1."),
          "J": ("Judgment failures", "judgment-failures", "Judge", "The judge refused an artifact before its first instruction. Exit code 2."),
          "R": ("Stops at run time", "stops-at-run-time", "Run time", "The program was <em>doomed</em>: nothing more was executed. A web server stops only the one request, and goes on. Exit code 3.")}

e = html.escape
upper = lambda text: text[:1].upper() + text[1:]
coded = lambda text: re.sub(r"\b([BJR]\d{3})\b", lambda m: f'<a href="errors#{m[1].lower()}">{m[1]}</a>', e(text, quote=False))
search_field = lambda says: f'<label class="find">{icon("search")}<span class="hide">{says}</span><input type="search" name="find" placeholder="{says}" autocomplete="off" autocapitalize="off" spellcheck="false" enterkeyhint="search"></label>'

def chips(name, legend, choices):
    """Radio buttons that look like chips: the keyboard and screen readers know them already."""
    made = "".join(f'<label><input type="radio" name="{name}" value="{e(value)}"{"" if value else " checked"}><span class="chip">{e(says)}</span></label>' for value, says in choices)
    return f'<fieldset><legend>{legend}</legend><div>{made}</div></fieldset>'

def filters(what, one, many, *parts):
    """The form above a list. site/filter.js reads it; without scripts it is not shown and the list is whole."""
    return (f'<form class="filter pane scripted" role="search" aria-label="Filter the {what}" data-one="{one}" data-many="{many}">{"".join(parts)}'
            f'<p class="state"><output></output><button type="reset" hidden>Show all</button></p></form>')

def between(text, begin, end):
    if begin not in text: sys.exit(f"site/reference.py does not find `{begin}`. It moved: correct site/reference.py")
    return text.split(begin, 1)[1].split(end, 1)[0]

def names(source, table):
    """One table of names.rs, as [name, form, what]."""
    literal = r'"(?:[^"\\]|\\.)*"'
    found = re.findall(rf"\bn\(\s*({literal}),\s*({literal}),\s*({literal}),?\s*\)", between(source, f"const {table}: &[Name] = &[", "\n];"))
    return [[json.loads(part) for part in entry] for entry in found]

def functions(recipes):
    """Everything about each built-in, or a clear word about what is missing."""
    code, shown, own = read(BUILTINS), read(NAMES), json.loads(read(RULES))
    enum = dict(re.findall(r'^\s*(\w+) = "([\w.]+)"', between(code, "Builtin {", "\n    }\n"), re.M))
    words = lambda part: re.findall(r"Builtin::(\w+)", part)
    hidden = set(words(between(between(code, "fn from_source", "\n    }\n"), "Some(", ")")))
    rename = {enum[a]: b for a, b in re.findall(r'Builtin::(\w+) => "([\w.]+)"', between(code, "fn source_name", "\n    }\n"))}
    written = {rename.get(name, name) for variant, name in enum.items() if variant not in hidden or name in rename}
    apart = {enum[v] for v in words(between(code, "fn takes_apart", "\n    }\n"))}
    caps, needs = dict(re.findall(r'(\w+) = "([\w.]+)"', between(code, "Cap {", "\n    }\n"))), {}
    for arm, cap in re.findall(r"((?:Builtin::\w+\s*\|?\s*)+)=>\s*Some\(Cap::(\w+)\)", between(code, "pub fn cap(self)", "\n    }\n")):
        for variant in words(arm): needs[rename.get(enum[variant], enum[variant])] = caps[cap]

    listed, rules = {n[0]: n for n in names(shown, "BUILTINS")}, own["functions"]
    wrong = [f"{NAMES} has no line for `{n}`: add it to BUILTINS" for n in sorted(written - listed.keys())]
    wrong += [f"{NAMES} has `{n}`, and {BUILTINS} does not" for n in sorted(listed.keys() - written)]
    wrong += [f'{RULES} has no entry for `{n}`: add "{n}": "..." to "functions", with what happens to untrusted and secret values, in one or two sentences' for n in sorted(written - rules.keys() - apart)]
    wrong += [f"{RULES} has `{n}`, and {BUILTINS} does not: take it out" for n in sorted(rules.keys() - written)]
    tables = {t: names(shown, t) for t in ("CAPABILITIES", "KEYWORDS", "CONTRACTS", "TYPES")}
    known = written | {n[0] for t in tables.values() for n in t}
    wrong += [f'{RULES} has `{n}` in "also", and there is no such name: take it out' for n in sorted(own["also"].keys() - known)]
    sections = {}
    for name in listed:
        call, heading = re.compile(rf"(?<![\w.]){re.escape(name)}[(\[]"), None
        for line in read("SPEC.md").splitlines():
            if line.startswith("#"): heading = line.lstrip("# ")
            elif call.search(line) and (name not in sections or line.startswith("| `") and not sections[name][1]): sections[name] = (heading, line.startswith("| `"))
        if name not in sections: wrong.append(f"SPEC.md does not say what `{name}` does: add it to a table of built-ins")
    if wrong: sys.exit("The page of the built-in functions is not complete.\n  " + "\n  ".join(wrong))

    heads = {n.partition(".")[0] for n in listed if "." in n}
    found = []
    for name, form, what in listed.values():
        module = name.partition(".")[0]
        call = re.compile(rf"(?<![\w.]){re.escape(name)}(?:\[[\w\[\]]+\])?\(")
        found.append(dict(name=name, form=form, what=what, labels=rules.get(name) or own["parts"], apart=name not in rules, module=module if module in heads else "basics", needs=needs.get(name),
                          section=sections[name][0], recipes=[r for r in recipes if call.search(r[2])], also=own["also"].get(name, "")))
    order = ["basics", *dict.fromkeys(f["module"] for f in found if f["module"] != "basics")]
    return sorted(found, key=lambda f: order.index(f["module"])), order, own, tables

def functions_page(recipes):
    """The page, and what the search has to know about it: [name, id, text, also]."""
    found, order, own, tables = functions(recipes)
    title = lambda module: own["modules"].get(module, module)
    form = filters("built-in functions", "entry", "entries", search_field("Name, type or word"),
                   chips("module", "Module", [("", "All"), *((m, "basics" if m == "basics" else m) for m in order)]),
                   chips("needs", "Needs", [("", "Anything"), ("nothing", "nothing"), *((c, c) for c in dict.fromkeys(f["needs"] for f in found if f["needs"]))]))
    out, index = [], []
    for module in order:
        out.append(f'<section data-group><h2 id="{module}">{e(title(module))}</h2>')
        for f in (f for f in found if f["module"] == module):
            facts = [f'Needs <a href="#needs-{f["needs"]}"><code>{f["needs"]}</code></a>' if f["needs"] else "Needs nothing", f'<a href="spec#{slug(f["section"])}">Section {e(f["section"])}</a>']
            facts += [f'<a href="cookbook#{r[0]}">{e(r[1])}</a>' for r in f["recipes"][:1]]
            out.append(f'<article class="builtin" id="{f["name"]}" data-item data-module="{module}" data-needs="{f["needs"] or "nothing"}" data-words="{e(f["also"])}"><div><h3><a class="anchor" href="#{f["name"]}">{f["name"]}</a></h3><pre><code class="doom">{e(f["form"])}</code></pre></div>'
                       f'<div><p>{coded(f["what"])}</p><p class="labels">{icon("tag")}<span><span class="hide">Labels: </span>{coded(f["labels"])}</span></p><ul class="facts">{"".join(f"<li>{x}</li>" for x in facts)}</ul></div></article>')
            index.append((f["name"], f["name"], f'{f["form"]} {f["what"]} {f["labels"]}', f["also"]))
        out.append("</section>")
    for table, id, head, says, prefix, kind in [("CAPABILITIES", "capabilities", "Capabilities", "What a module may name behind <code>needs</code>. Everything else is out of reach.", "needs-", "capability"),
                                                ("KEYWORDS", "words", "Words of the language", "", "word-", "word"), ("TYPES", "types", "Types", "", "type-", "type")]:
        rows = ""
        for name, written, what in tables[table] + (tables["CONTRACTS"] if table == "KEYWORDS" else []):
            also = own["also"].get(name, "")
            rows += f'<tr id="{prefix}{name}" data-item data-words="{e(also)}"><th scope="row"><a class="anchor" href="#{prefix}{name}">{e(name)}</a></th><td><code>{e(written)}</code></td><td>{coded(what)}</td></tr>'
            index.append((name, prefix + name, f"{kind}. {written} {what}", also))
        out.append(f'<section data-group><h2 id="{id}">{head}</h2>{f"<p>{says}</p>" if says else ""}<div class="scroll" tabindex="0" role="region" aria-label="{head}"><table class="terms"><thead><tr><th scope="col">Name</th><th scope="col">Written</th><th scope="col">Means</th></tr></thead><tbody>{rows}</tbody></table></div></section>')
    intro = f"<p>All {len(found)} functions that are part of the language, with the capability that each one needs and what becomes of untrusted and secret values. Your editor shows them while you type.</p>"
    return intro + form + nothing() + "".join(out), index

def nothing():
    return '<p class="nothing" hidden>Nothing here has all of that. <button type="button" class="button deep small" data-reset>Show all</button></p>'

def programs(example):
    """The wrong and the right program, with the lines marked in which they differ."""
    wrong, right = example["wrong"].rstrip().split("\n"), example["right"].rstrip().split("\n")
    marked = [set(), set()]
    for kind, a, b, c, d in difflib.SequenceMatcher(None, wrong, right, autojunk=False).get_opcodes():
        if kind != "equal": marked[0].update(range(a, b)); marked[1].update(range(c, d))
    def one(name, lines, marks, look, sign):
        text = "\n".join(f'<span class="{look}">{e(l, quote=False)}</span>' if i in marks and l.strip() else e(l, quote=False) for i, l in enumerate(lines))
        return f'<figure class="{name.lower()}"><figcaption>{icon(sign)}{name}</figcaption><div class="code"><pre tabindex="0"><code class="doom">{text}</code></pre></div></figure>'
    return '<div class="pair">' + one("Wrong", wrong, marked[0], "was", "stop") + one("Right", right, marked[1], "now", "check") + "</div>"

def errors_page(rules):
    """The page, and what the search has to know about it. The ids are the ones that the compiler and the editors link to."""
    if left := [r["code"] for r in rules if r["code"] not in CODES]: sys.exit(f"{', '.join(left)}: say what it is about, in SUBJECTS of site/reference.py")
    if gone := CODES.keys() - {r["code"] for r in rules}: sys.exit(f"{', '.join(sorted(gone))} is in SUBJECTS of site/reference.py, and Doom does not have it")
    if left := [r["code"] for r in rules if r["code"][0] not in PHASES]: sys.exit(f"site/reference.py knows no phase for {', '.join(left)}")
    form = filters("error codes", "code", "codes", search_field("Code or word"), chips("when", "When", [("", "All"), *((k, f"{k}  {v[2]}") for k, v in PHASES.items())]),
                   chips("about", "About", [("", "Everything"), *((s, s) for s in SUBJECTS)]))
    data = lambda r: f'data-item data-when="{r["code"][0]}" data-about="{CODES[r["code"]]}"'
    index, body, known = "", "", []
    for letter, (title, id, _, about) in PHASES.items():
        some = [r for r in rules if r["code"][0] == letter]
        index += f'<div data-group><p><a href="#{id}">{title}</a></p><ul>' + "".join(f'<li {data(r)} data-row data-words="{r["code"]} {e(r["title"])}"><a href="#{r["code"].lower()}"><b>{r["code"]}</b> {e(r["title"])}</a></li>' for r in some) + "</ul></div>"
        body += f'<section data-group><h2 id="{id}">{title}</h2><p>{about}</p>'
        for r in some:
            code, title_ = r["code"], upper(r["title"])
            cwe = "".join(f'<li><a href="https://cwe.mitre.org/data/definitions/{c[4:]}.html">{c}</a></li>' for c in r.get("cwe", []))
            body += (f'<article class="error" id="{code.lower()}" {data(r)}><h3><a class="anchor" href="#{code.lower()}"><b>{code}</b> {e(title_)}</a></h3><ul class="facts"><li>{CODES[code]}</li>{cwe}</ul>'
                     f'<p>{coded(r["why"])}</p><p class="fix"><b>Fix</b> {coded(r["fix"])}</p>{programs(r["example"]) if r.get("example") else ""}</article>')
            known.append((code, code.lower(), f'{title_}. {r["why"]} Fix: {r["fix"]} {" ".join(r.get("cwe", []))}', "", title_))
        body += "</section>"
    intro = "<p>Each message of Doom has a code. <code>doom explain B030</code> shows the same text in the terminal, and <code>doom explain --json</code> gives all of it as data.</p>"
    return f'{intro}{form}{nothing()}<nav class="codes" aria-label="All codes">{index}</nav>{body}', known
