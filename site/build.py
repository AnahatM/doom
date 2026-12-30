#!/usr/bin/env python3
"""Builds the web site into site/out.

    cargo build --release
    pip install markdown
    python3 site/build.py [--wasm doom.wasm] [--address https://...]
    python3 -m http.server -d site/out

Colours, logo and charts come from docs/assets/draw.py, the guides from docs/, the table of flaws from the
stored results, and what the compiler says about each program from the compiler. Without --wasm the page shows
those answers and cannot check a changed program.
"""
import argparse, html, json, math, os, posixpath, re, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OUT = os.path.join(HERE, "out")
REPO = "https://github.com/AnahatM/doom"
sys.path.insert(0, os.path.join(ROOT, "docs", "assets"))
sys.dont_write_bytecode = True
import draw
sys.path.insert(0, HERE)
from icons import icon

# Page of the site: source, title, and one line for the landing page if it is listed there.
GUIDES = [("getting-started", "docs/getting-started.md", "Getting started", "Build it, run the examples, write a first program"),
          ("language", "docs/language.md", "The language", "Types, capabilities, templates and secrets"),
          ("contracts", "docs/contracts.md", "Contracts", "Promises that the machine checks, and proofs"),
          ("cookbook", "docs/cookbook.md", "Cookbook", "Short programs to copy"),
          ("web", "docs/web.md", "Web programs", "Routes, log-in and calls to other servers"),
          ("packages", "docs/packages.md", "Packages and deployment", None),
          ("tools", "docs/tools.md", "Tools", None),
          ("editors", "docs/editors.md", "Editors", None),
          ("errors", "docs/errors.md", "Error codes", None),
          ("security", "docs/security.md", "Security model", "Guarantees, and known limits"),
          ("architecture", "docs/architecture.md", "Architecture", None),
          ("performance", "docs/performance.md", "Performance", None),
          ("compare", "docs/compare/README.md", "Comparison", None),
          ("spec", "SPEC.md", "Specification", None),
          ("lexicon", "docs/lexicon.md", "Lexicon", None),
          ("contributing", "CONTRIBUTING.md", "Contributing", None),
          ("changelog", "CHANGELOG.md", "Changelog", None)]
# The two long texts, with pages of their own: source, PDF, short name, and what the landing page says.
ARTICLES = [("beginners-guide", "docs/beginners-guide.md", "beginners-guide.pdf", "Beginner's guide", "Five small programs, from splitting a bill to a message board on the web. You need no security knowledge."),
            ("paper", "docs/paper.md", "doom-paper.pdf", "The paper", "Why a known flaw should be treated like a syntax error, how Doom does it, and how it was attacked.")]
PAGES = {source: name + ".html" for name, source, *_ in GUIDES + ARTICLES} | {"docs/README.md": "index.html"}
FLAWS = dict(sql="SQL built from strings", page="A visitor's script in a page", command="A visitor's text in a shell command", path="../ in a file name",
             key="A key in the source", literal="A password in the source", log="A key written to the output", host="The visitor chooses the server",
             fast="A password under a fast hash", ignored="A password check nobody reads", missing="A value that is not there", outside="An index out of bounds",
             overflow="A number that is too large", freed="Memory used after it was freed", race="Two threads, one counter", library="A helper that reads private files",
             record="Somebody else's record", endless="A loop without an end", forged="A forged line of output", clear="A password stored as it is")

def read(*path):
    with open(os.path.join(ROOT, *path), encoding="utf-8") as fh: return fh.read()

def write(name, text):
    os.makedirs(os.path.dirname(os.path.join(OUT, name)), exist_ok=True)
    with open(os.path.join(OUT, name), "w", encoding="utf-8", newline="\n") as fh: fh.write(text)

def fill(template, **values):
    """Puts every value in its place, and stops if one is missing."""
    return re.sub(r"\{\{(\w+)\}\}", lambda m: str(values[m[1]]), template)

def compiled(source):
    """What `doom build --json` says, in the form of the compiler in the page."""
    doom = os.path.join(ROOT, "target", "release", "doom" + (".exe" if os.name == "nt" else ""))
    if not os.path.exists(doom): sys.exit("build Doom first: cargo build --release")
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, "a.doom"), "w", encoding="utf-8", newline="\n") as fh: fh.write(source)
        done = subprocess.run([doom, "build", "a.doom", "--json"], cwd=d, capture_output=True, encoding="utf-8")
    answer = json.loads(done.stdout)
    keep = lambda f: {k: f[k] for k in ("line", "code", "message") if k in f}
    return {"ok": answer["ok"], "findings": [keep(f) for f in answer["findings"]], "hardened": [keep(h) for h in answer.get("hardened", [])]}

def verdict(answer):
    """The same markup that page.js makes."""
    e = html.escape
    if answer["ok"]:
        items = "".join(f'<li><a href="#code" data-line="{h["line"]}">Line {h["line"]}</a> {e(h["message"])}</li>' for h in answer["hardened"])
        return f'<p class="word sealed" data-word="Sealed">Sealed</p><p>{"Repaired for you:" if items else "Nothing to repair."}</p><ul>{items}</ul>'
    items = "".join(f'<li><a href="#code" data-line="{f["line"]}">Line {f["line"]}</a> <a class="rule" href="docs/errors.html#{f["code"].lower()}">{f["code"]}</a> {e(f["message"])}</li>' for f in answer["findings"])
    return f'<p class="word refused" data-word="Refused">Refused</p><p>It never runs.</p><ul>{items}</ul>'

def attempts():
    found = []
    for name in sorted(os.listdir(os.path.join(HERE, "attempts"))):
        title, _, source = read("site", "attempts", name).partition("\n")
        found.append((title.removeprefix("//! "), source.rstrip("\n")))
    return found

def stopped():
    """How many of the twenty flaws Doom stops, in a word."""
    part = next(p for p in read("docs", "compare", "results-flaws.txt").split("== ") if p.startswith("Doom"))
    through = sum(line[10:].startswith("THROUGH") for line in part.splitlines() if not line.startswith(" "))
    return {0: "Twenty", 1: "Nineteen", 2: "Eighteen"}[through]

def sigil():
    """The circle around the blade: rings that turn against each other, a star with seven points for the seven kinds of
    capability, and the words of the language where a spell would have its letters."""
    point = lambda r, turn: (320 + r * math.cos(math.radians(turn - 90)), 320 + r * math.sin(math.radians(turn - 90)))
    circle = lambda r, width, extra="": f'<circle cx="320" cy="320" r="{r}" fill="none" stroke-width="{width}"{extra}/>'
    ticks = lambda r, long, n, width: "".join('<path d="M{:.1f} {:.1f}L{:.1f} {:.1f}" stroke-width="{}"/>'.format(*point(r, i * 360 / n), *point(r + (long if i % 5 else long * 1.9), i * 360 / n), width) for i in range(n))
    star = "M" + "L".join("{:.1f} {:.1f}".format(*point(232, i * 3 * 360 / 7)) for i in range(7)) + "z"
    def written(name, r, words, size, gap):
        x, y = 320, 320 - r
        return (f'<path id="{name}" d="M{x} {y}a{r} {r} 0 1 1-.1 0" fill="none" stroke="none"/><text font-size="{size}" stroke="none"><textPath href="#{name}" textLength="{2 * math.pi * r - gap:.0f}">{html.escape(words)}</textPath></text>')
    knots = "".join('<g transform="translate({:.1f} {:.1f})"><circle r="21" stroke-width="2" class="knot"/><text text-anchor="middle" dominant-baseline="central" font-size="17" stroke="none">{}</text></g>'.format(*point(232, i * 360 / 7), l) for i, l in enumerate(("db", "fs", "net", "log", "key", "web", "run")))
    return (f'<svg class="sigil" viewBox="0 0 640 640" aria-hidden="true"><g class="ring a">{circle(312, 2)}{circle(270, 1)}{written("outer", 283, "judge { label { check { seal { refuse { stop { doom { ", 25, 10)}</g>'
            f'<g class="ring b">{ticks(248, 9, 90, 1.6)}{circle(246, 1.4)}</g><g class="ring c"><path d="{star}" fill="none" stroke-width="1.6"/>{circle(232, 1)}{knots}</g>'
            f'<g class="ring d">{circle(150, 1.4)}{circle(118, 1, " stroke-dasharray=" + chr(34) + "3 9" + chr(34))}{written("inner", 129, "untrusted + secret + personal + ", 17, 6)}</g></svg>')

def samples():
    """Short programs in tabs. Each one has to compile."""
    tabs, panels = "", ""
    for i, name in enumerate(sorted(os.listdir(os.path.join(HERE, "samples")))):
        head, _, source = read("site", "samples", name).partition("\n")
        title, _, says = head.removeprefix("//! ").partition(" | ")
        if not (answer := compiled(source.rstrip("\n") + "\n"))["ok"]: sys.exit(f"{name}: {answer['findings']}")
        tabs += f'<button type="button" role="tab" id="sample-{i}" aria-controls="panel-{i}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}>{icon(("lock", "server", "key", "file", "judge")[i])}{html.escape(title)}</button>'
        panels += f'<div role="tabpanel" id="panel-{i}" aria-labelledby="sample-{i}"{"" if i == 0 else " hidden"}><p>{html.escape(says)}</p><pre class="sheet pane" tabindex="0"><code class="doom">{html.escape(source.rstrip())}</code></pre></div>'
    return tabs, panels

def fast():
    """The section about speed, once Doom is ahead of Python everywhere."""
    lines = read("docs", "compare", "results-speed.txt").splitlines()
    names = lines[1].split()[1:]
    rows = {l.split()[0]: dict(zip(names, map(float, l.split()[1:]))) for l in lines[2:7]}
    if not all(t["Doom"] < t["Python"] for t in rows.values()): return ""
    says = {"hello": "Start and print", "fib": "7 million calls", "collatz": "Arithmetic in loops", "page": "200 pages of HTML", "data": "20,000 SQL statements"}
    bars = "".join(f'<li><span>{says[t]}</span><i style="--part:{r["Doom"] / r["Python"]:.3f}"><u></u></i><b>{r["Python"] / r["Doom"]:.1f}× faster</b><span>{r["Doom"]:.0f} ms, Python {r["Python"]:.0f} ms</span></li>' for t, r in rows.items())
    return f'<section class="row fast" aria-labelledby="fast-title"><header class="rail"><h2 id="fast-title">Swift judgment</h2><p>Every label and every effect checked, and still faster than Python.</p><a href="docs/performance.html">All measurements</a></header><div class="stage"><ul class="race">{bars}</ul></div></section>'

def outcomes():
    """{language: {flaw: what happened}}, with Doom first."""
    results, language = {}, None
    for line in read("docs", "compare", "results-flaws.txt").splitlines():
        if line.startswith("=="): language = line.split()[1]; results[language] = {}
        elif line.strip() and not line.startswith(" "): results[language][line.split()[0]] = re.split(r",| \(", line[10:44].strip())[0].lower()
    return {"Doom": results.pop("Doom"), **results}

def waffle():
    """Twenty squares for each language, one for each attack. A filled one was stopped."""
    columns = ""
    for language, found in outcomes().items():
        stopped = sum(r != "through" for r in found.values())
        # The stopped ones come first, so that the squares also read as a bar.
        order = sorted(FLAWS, key=lambda f: found[f] == "through")
        squares = "".join(f'<i data-flaw="{f}" data-said="{html.escape(FLAWS[f])}: {found[f]}"{"" if found[f] == "through" else " class=held"}></i>' for f in order)
        columns += f'<li><div class="squares" aria-hidden="true">{squares}</div><b>{stopped}</b><span>{html.escape(language)}</span></li>'
    return f'<ul class="waffle" aria-label="Attacks stopped, of twenty">{columns}</ul>'

def matrix():
    results = outcomes()
    words = {"not possible": "cannot be written"}
    head = "".join(f'<th scope="col">{html.escape(l)}</th>' for l in results)
    rows = ""
    for flaw, title in FLAWS.items():
        cells = [results[l][flaw] for l in results]
        rows += f'<tr><th scope="row">{html.escape(title)}</th>' + "".join(f'<td class="{"through" if c == "through" else "caught"}">{words.get(c, c)}</td>' for c in cells) + "</tr>"
    total = "".join(f"<td>{sum(r == 'through' for r in results[l].values())}</td>" for l in results)
    return f'<table><thead><tr><th scope="col">Mistake</th>{head}</tr></thead><tbody>{rows}</tbody><tfoot><tr><th scope="row">Got through</th>{total}</tr></tfoot></table>'

def slug(text, _=None): return re.sub(r"[^\w -]", "", text).lower().replace(" ", "-")

def guide(source):
    """A Markdown file as HTML, with links that work on the site, and its second headings."""
    import markdown
    made = markdown.Markdown(extensions=["tables", "fenced_code", "sane_lists", "toc"], extension_configs={"toc": {"slugify": slug}})
    text = made.convert(read(*source.split("/")))
    def link(m):
        name, target = m[1], html.unescape(m[2])
        if re.match(r"[a-z]+:|#", target): return m[0]
        path, _, part = target.partition("#")
        path = posixpath.normpath(posixpath.join(posixpath.dirname(source), path))
        if path.startswith("docs/assets/"): new = "../" + path.removeprefix("docs/")
        elif path.startswith("docs/pdf/"): new = "../" + path.removeprefix("docs/")
        elif path in PAGES: new = PAGES[path]
        else: new = f"{REPO}/blob/main/{path}"
        return f'{name}="{html.escape(new)}{"#" + part if part else ""}"'
    text = re.sub(r'\b(href|src)="([^"]+)"', link, text)
    text = text.replace("<table>", '<div class="scroll" tabindex="0"><table>').replace("</table>", "</table></div>").replace("<pre>", '<pre tabindex="0">')
    found = [t for top in made.toc_tokens for t in top["children"]]
    return text, found

def article(source):
    """One of the long texts: its title, the line below it, the text, its headings and the minutes it takes. References such as
    [12] and Section 5.6 become links."""
    text, found = guide(source)
    title, byline, text = re.fullmatch(r"<h1[^>]*>(.*?)</h1>\n<p>(.*?)</p>\n(.*)", text, re.S).groups()
    body, _, listed = text.partition('<h2 id="references">')
    numbers = {t["name"].split(" ")[0].rstrip("."): t["id"] for h in found for t in [h, *h["children"]] if t["name"][0].isdigit()}
    total = listed.count("<li>")
    cite = lambda m: "[" + re.sub(r"\d+", lambda n: f'<a href="#ref-{n[0]}">{n[0]}</a>' if 0 < int(n[0]) <= total else n[0], m[1]) + "]"
    parts = re.split(r"(<pre.*?</pre>|<code>.*?</code>|<h[23].*?</h[23]>)", body, flags=re.S)
    for i in range(0, len(parts), 2):
        if total: parts[i] = re.sub(r"\[(\d+(?:, \d+)*)\]", cite, parts[i])
        parts[i] = re.sub(r"\bSection (\d+(?:\.\d+)?)", lambda m: f'<a href="#{numbers[m[1]]}">{m[0]}</a>' if m[1] in numbers else m[0], parts[i])
    count = iter(range(1, total + 1))
    if listed: listed = '<h2 id="references">' + re.sub("<li>", lambda _: f'<li id="ref-{next(count)}">', listed)
    return title, byline, "".join(parts) + listed, found, max(1, round(len(re.sub("<[^>]+>", " ", body).split()) / 220))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--wasm", help="the compiler for the browser, from site/compiler")
    ap.add_argument("--address", default="https://doom.anahatmudgal.com/", help="where the site will be")
    a = ap.parse_args()
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(OUT)
    shutil.copytree(os.path.join(HERE, "fonts"), os.path.join(OUT, "fonts"))
    shutil.copytree(os.path.join(ROOT, "docs", "assets"), os.path.join(OUT, "assets"), ignore=shutil.ignore_patterns("*.py", "__pycache__"))
    shutil.copytree(os.path.join(ROOT, "docs", "pdf"), os.path.join(OUT, "pdf"))
    if a.wasm: shutil.copy(a.wasm, os.path.join(OUT, "doom.wasm"))
    colours = {n.lower(): getattr(draw, n) for n in ("NIGHT", "MOSS", "HEDGE", "LEAF", "FERN", "LIME", "GLARE", "TEXT", "QUIET")}
    write("style.css", ":root{" + "".join(f"--{k}:{v};" for k, v in colours.items()) + "}\n" + read("site", "style.css"))
    brand = lambda ink, *mark: f'<svg viewBox="0 0 476 100" width="476" height="100" aria-hidden="true">{draw.mark(0, 0, 100, *mark)}{draw.word(118, 100, 70, ink)}</svg>'
    footer = fill(read("site", "footer.html"), repo=REPO)
    for plain in ("llms.txt", "_headers"): shutil.copy(os.path.join(HERE, plain), OUT)
    listed = [g for g in GUIDES if os.path.exists(os.path.join(ROOT, g[1]))]
    tries = [(title, source, compiled(source)) for title, source in attempts()]
    write("attempts.json", json.dumps([{"source": s, "answer": v} for _, s, v in tries]))
    tabs, panels = samples()
    long = {name: article(source) for name, source, *_ in ARTICLES}
    page = re.sub(r"\{\{icon:(\w+)\}\}", lambda m: icon(m[1]), read("site", "index.html"))
    write("index.html", fill(page, site=a.address, lime=draw.LIME, repo=REPO, footer=footer,
        brand=brand(draw.TEXT),
        attempts="".join(f'<button type="button" data-attempt="{i}" aria-pressed="{str(i == 0).lower()}">{html.escape(t[0])}</button>' for i, t in enumerate(tries)),
        painted=html.escape(tries[0][1]), first=html.escape(tries[0][1]), verdict=verdict(tries[0][2]), matrix=matrix(), waffle=waffle(), **{f"minutes{i}": long[a[0]][4] for i, a in enumerate(ARTICLES)}, **{f"about{i}": html.escape(a[4]) for i, a in enumerate(ARTICLES)},
        sigil=sigil(), raw=REPO.replace("github.com", "raw.githubusercontent.com") + "/main", stopped=stopped(), sampletabs=tabs, samples=panels, fast=fast(),
        guides="".join(f'<li><a href="docs/{n}.html"><b>{t}</b><span>{d}</span></a></li>' for n, _, t, d in listed if d)))
    for name, source, title, *_ in [("index", "docs/README.md", "Documentation"), *listed]:
        text, found = guide(source)
        here = "<p>On this page</p><ul>" + "".join(f'<li><a href="#{t["id"]}">{t["name"]}</a></li>' for t in found) + "</ul>" if len(found) > 2 else ""
        menu = "".join(f'<li><a href="{n}.html"{" aria-current=page" if n == name else ""}>{t}</a></li>' for n, t in [(a[0], a[3]) for a in ARTICLES] + [(g[0], g[2]) for g in listed])
        write(f"docs/{name}.html", fill(read("site", "guide.html"), title=title, night=draw.NIGHT, repo=REPO, brand=brand(draw.TEXT), guides=menu, text=text, here=here, footer=footer))
    for i, (name, _, pdf, _, line) in enumerate(ARTICLES):
        title, byline, text, found, minutes = long[name]
        here = "".join(f'<li><a href="#{t["id"]}">{t["name"]}</a></li>' for t in found)
        after = ARTICLES[(i + 1) % len(ARTICLES)][0]
        write(f"docs/{name}.html", fill(read("site", "article.html"), title=title, line=html.escape(line), author=byline.split(" · ")[0], site=a.address, lime=draw.LIME, repo=REPO,
            brand=brand(draw.TEXT), byline=byline, minutes=minutes, pdf=pdf, here=here, text=text, next=after, nexttitle=long[after][0], footer=footer))
    for script in ("page.js", "light.js", "ascii.js", "blade.js", "flow.js", "touch.js", "colour.js", "relic.js", "runes.js"): shutil.copy(os.path.join(HERE, script), OUT)
    broken = check()
    print(f"{len(listed) + len(ARTICLES) + 2} pages in {OUT}" + ("" if a.wasm else ", without the compiler"))
    if broken: sys.exit("\n".join(broken))

def check():
    """Every link inside the site that leads nowhere."""
    pages, broken = {}, []
    for folder, _, names in os.walk(OUT):
        for n in names:
            path = os.path.join(folder, n)
            pages[os.path.relpath(path, OUT).replace(os.sep, "/")] = open(path, encoding="utf-8").read() if n.endswith(".html") else ""
    for page, text in pages.items():
        for target in re.findall(r'\b(?:href|src)="([^"]+)"', text):
            if re.match(r"[a-z]+:", target): continue
            path, _, part = html.unescape(target).partition("#")
            to = posixpath.normpath(posixpath.join(posixpath.dirname(page), path)) if path else page
            to = "index.html" if to == "." else to + "/index.html" if to + "/index.html" in pages else to
            if to not in pages: broken.append(f"{page}: {target} is not there")
            elif part and f'id="{part}"' not in pages[to]: broken.append(f"{page}: {target} has no such heading")
    return broken

if __name__ == "__main__":
    main()
