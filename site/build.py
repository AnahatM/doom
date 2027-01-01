#!/usr/bin/env python3
"""Builds the web site into site/out.

    cargo build --release
    pip install markdown
    python3 site/build.py [--wasm doom.wasm] [--address https://...]
    python3 site/serve.py

Colours, logo and charts come from docs/assets/draw.py, the guides from docs/, the table of flaws from the
stored results, and what the compiler says about each program from the compiler. Without --wasm the page shows
those answers and cannot check a changed program. site/publish.py does all of these steps.

This file makes the landing page. docs.py makes the documentation, and pages.py lists what is in it.
"""
import argparse, html, json, math, os, posixpath, re, shutil, subprocess, sys, tempfile

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(os.path.dirname(HERE), "docs", "assets")]
import draw, seo
from common import CHANNELS, OUT, RAW, REPO, ROOT, command, fill, read, write
from docs import Shell, documentation
from icons import icon
from pages import ARTICLES, BY_NAME, FIRST, LINKS, LISTED

# Modules of scripts, for the landing page and for the documentation.
SCRIPTS = ("page.js", "light.js", "shaders.js", "ascii.js", "blade.js", "flow.js", "touch.js", "colour.js", "relic.js", "runes.js", "copy.js", "guide.js", "search.js", "filter.js", "moved.js")

FLAWS = dict(sql="SQL built from strings", page="A visitor's script in a page", command="A visitor's text in a shell command", path="../ in a file name",
             key="A key in the source", literal="A password in the source", log="A key written to the output", host="The visitor chooses the server",
             fast="A password under a fast hash", ignored="A password check nobody reads", missing="A value that is not there", outside="An index out of bounds",
             overflow="A number that is too large", freed="Memory used after it was freed", race="Two threads, one counter", library="A helper that reads private files",
             record="Somebody else's record", endless="A loop without an end", forged="A forged line of output", clear="A password stored as it is")

def compiled(source):
    """What `doom build --json` says, in the form of the compiler in the page."""
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, "a.doom"), "w", encoding="utf-8", newline="\n") as fh: fh.write(source)
        done = subprocess.run([command(), "build", "a.doom", "--json"], cwd=d, capture_output=True, encoding="utf-8")
    answer = json.loads(done.stdout)
    keep = lambda f: {k: f[k] for k in ("line", "code", "message") if k in f}
    return {"ok": answer["ok"], "findings": [keep(f) for f in answer["findings"]], "hardened": [keep(h) for h in answer.get("hardened", [])]}

def verdict(answer):
    """The same markup that page.js makes."""
    e = html.escape
    if answer["ok"]:
        items = "".join(f'<li><a href="#code" data-line="{h["line"]}">Line {h["line"]}</a> {e(h["message"])}</li>' for h in answer["hardened"])
        return f'<p class="word sealed" data-word="Sealed">Sealed</p><p>{"Repaired for you:" if items else "Nothing to repair."}</p><ul>{items}</ul>'
    items = "".join(f'<li><a href="#code" data-line="{f["line"]}">Line {f["line"]}</a> <a class="rule" href="docs/errors#{f["code"].lower()}">{f["code"]}</a> {e(f["message"])}</li>' for f in answer["findings"])
    return f'<p class="word refused" data-word="Refused">Refused</p><p>It never runs.</p><ul>{items}</ul>'

def attempts():
    found = []
    for name in sorted(os.listdir(os.path.join(HERE, "attempts"))):
        title, _, source = read(f"site/attempts/{name}").partition("\n")
        found.append((title.removeprefix("//! "), source.rstrip("\n")))
    return found

def stopped():
    """How many of the twenty flaws Doom stops, in a word."""
    part = next(p for p in read("docs/compare/results-flaws.txt").split("== ") if p.startswith("Doom"))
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
        head, _, source = read(f"site/samples/{name}").partition("\n")
        title, _, says = head.removeprefix("//! ").partition(" | ")
        if not (answer := compiled(source.rstrip("\n") + "\n"))["ok"]: sys.exit(f"{name}: {answer['findings']}")
        tabs += f'<button type="button" role="tab" id="sample-{i}" aria-controls="panel-{i}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}>{icon(("lock", "page", "server", "machine", "key", "file", "judge")[i])}{html.escape(title)}</button>'
        panels += f'<div role="tabpanel" id="panel-{i}" aria-labelledby="sample-{i}"{"" if i == 0 else " hidden"}><p>{html.escape(says)}</p><pre class="sheet pane" tabindex="0"><code class="doom">{html.escape(source.rstrip())}</code></pre></div>'
    return tabs, panels

def windows():
    """Three apps, each as it looks on a large and on a small screen. The one in front comes first."""
    shown = (("ledger", "An invoice in Ledger, with its lines, the tax and the amount to pay"), ("helpdesk", "A ticket in Helpdesk, with a picture that a visitor sent and the answer"), ("watchtower", "Watchtower: six suspects, the attacks of each hour and what they tried"))
    return "".join(f'<picture data-at="{i}"><source media="(max-width: 52rem)" srcset="apps/{name}-phone.webp" width="480" height="935"><img src="apps/{name}.webp" alt="{says}" width="1280" height="824" loading="lazy" decoding="async"></picture>' for i, (name, says) in enumerate(shown))

def said(*words):
    """What the compiler prints about the programs in site/explained. The page shows its own words."""
    done = subprocess.run([command(), *words], cwd=os.path.join(HERE, "explained"), capture_output=True, encoding="utf-8")
    # 4 says that something became wider, which is what the page shows.
    if done.returncode not in (0, 4): sys.exit(f"doom {' '.join(words)}: {done.stdout}{done.stderr}")
    return done.stdout.splitlines()

def proof():
    """A promise that does not hold, and the value that breaks it."""
    source = read("site/explained/size.doom").partition("\nfn main")[0].partition("\n\n")[2].rstrip()
    line, why = said("prove", "size.doom")[:2]
    state, _, promise = line.split(":", 2)[2].split(None, 2)
    e = html.escape
    return (f'<pre tabindex="0"><code class="doom">{e(source)}</code></pre><ul class="finds"><li><b>{e(state)}</b><span><code>{e(promise)}</code></span></li></ul>'
            f'<p class="because">{re.sub(r"(?<=with )(.+)$", lambda m: f"<code>{e(m[1])}</code>", why.strip())}</p>')

def review():
    """What a program may do that it could not do yesterday."""
    rows = [re.match(r"(WIDER|LOOK) +\w+ +(.+?) +\(today\.doom:\d+\)$", line) for line in said("review", "yesterday.doom", "today.doom")]
    return '<ul class="finds">' + "".join(f'<li class="{m[1].lower()}"><b>{m[1]}</b><span>{html.escape(m[2])}</span></li>' for m in rows if m) + "</ul>"

def fast():
    """The section about speed, if Doom is clearly ahead of Python in most tasks. It shows all of them, also one that is slower."""
    # Only with times of this version.
    measured = json.loads(read("docs/measured.json")).get("tasks", {}).get("version")
    if f'version = "{measured}"' not in read("Cargo.toml"): return ""
    lines = read("docs/compare/results-speed.txt").splitlines()
    names = lines[1].split()[1:]
    rows = {l.split()[0]: dict(zip(names, map(float, l.split()[1:]))) for l in lines[2:7]}
    ahead = sum(t["Doom"] < t["Python"] * 0.97 for t in rows.values())
    if ahead < 4: return ""
    def beside(r):
        part = r["Doom"] / r["Python"]
        return f"<b>{1 / part:.1f}× faster</b>" if part < 0.97 else f'<b class="slower">{part - 1:.0%} slower</b>' if part > 1.03 else '<b class="slower">as fast</b>'
    says = {"hello": "Start and print", "fib": "7 million calls", "collatz": "Arithmetic in loops", "page": "200 pages of HTML", "data": "20,000 SQL statements"}
    bars = "".join(f'<li><span>{says[t]}</span><i style="--part:{min(1, r["Doom"] / r["Python"]):.3f}"><u></u></i>{beside(r)}<span>{r["Doom"]:.0f} ms, Python {r["Python"]:.0f} ms</span></li>' for t, r in rows.items())
    won = "faster than Python" if ahead == len(rows) else "faster than Python in four of five tasks"
    return f'<section class="row fast" aria-labelledby="fast-title"><header class="rail"><h2 id="fast-title">Swift judgment</h2><p>Every label and every effect checked, and still {won}.</p><a href="docs/performance">All measurements</a></header><div class="stage"><ul class="race">{bars}</ul></div></section>'

def outcomes():
    """{language: {flaw: what happened}}, with Doom first."""
    results, language = {}, None
    for line in read("docs/compare/results-flaws.txt").splitlines():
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

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--wasm", help="the compiler for the browser, from site/compiler")
    ap.add_argument("--address", default="https://doom-lang.com/", help="where the site will be")
    a = ap.parse_args()
    guides = {f"docs/{n}" for n in os.listdir(os.path.join(ROOT, "docs")) if n.endswith(".md")}
    if left := guides - LINKS.keys(): sys.exit(f"{', '.join(sorted(left))}: not on the site yet. Add a Page to GROUPS in site/pages.py")
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(OUT)
    shutil.copytree(os.path.join(HERE, "fonts"), os.path.join(OUT, "fonts"))
    shutil.copytree(os.path.join(ROOT, "docs", "assets"), os.path.join(OUT, "assets"), ignore=shutil.ignore_patterns("*.py", "__pycache__"))
    shutil.copytree(os.path.join(HERE, "apps"), os.path.join(OUT, "apps"))
    shutil.copytree(os.path.join(ROOT, "docs", "pdf"), os.path.join(OUT, "pdf"))
    if a.wasm: shutil.copy(a.wasm, os.path.join(OUT, "doom.wasm"))
    for plain in ("_headers", *SCRIPTS): shutil.copy(os.path.join(HERE, plain), OUT)
    colours = ":root{" + "".join(f"--{n.lower()}:{getattr(draw, n)};" for n in ("NIGHT", "MOSS", "HEDGE", "LEAF", "FERN", "LIME", "GLARE", "TEXT", "QUIET")) + "}\n"
    # One request for each page, and only the rules that it uses.
    write("style.css", colours + read("site/base.css") + read("site/style.css"))
    write("docs.css", colours + read("site/base.css") + read("site/docs.css"))
    brand = f'<svg viewBox="0 0 476 100" width="476" height="100" aria-hidden="true">{draw.mark(0, 0, 100)}{draw.word(118, 100, 70, draw.TEXT)}</svg>'
    channels = "".join(f'<a href="{address}" rel="me">{icon(sign)}<b>{service}</b> <span>{name}</span></a>' for sign, service, name, address in CHANNELS)
    footer = fill(read("site/footer.html"), repo=REPO, channels=channels)
    version = re.search(r'^version = "([^"]+)"', read("Cargo.toml"), re.M)[1]
    times = documentation(a.address, version, Shell(a.address, brand, footer))
    home(a.address, version, brand, footer, times)
    broken = check()
    print(f"{len(LISTED) + 3} pages in {OUT}" + ("" if a.wasm else ", without the compiler"))
    if broken: sys.exit("\n".join(broken))

def home(site, version, brand, footer, times):
    """The landing page."""
    tries = [(title, source, compiled(source)) for title, source in attempts()]
    write("attempts.json", json.dumps([{"source": s, "answer": v} for _, s, v in tries]))
    tabs, panels = samples()
    page = re.sub(r"\{\{icon:(\w+)\}\}", lambda m: icon(m[1]), read("site/index.html"))
    about = html.unescape(re.search(r'<meta name="description" content="([^"]+)"', page)[1])
    write("index.html", fill(page, site=site, lime=draw.LIME, repo=REPO, footer=footer, brand=brand, data=seo.home(site, REPO, version, about),
        attempts="".join(f'<button type="button" data-attempt="{i}" aria-pressed="{str(i == 0).lower()}">{html.escape(t[0])}</button>' for i, t in enumerate(tries)),
        painted=html.escape(tries[0][1]), first=html.escape(tries[0][1]), verdict=verdict(tries[0][2]), matrix=matrix(), waffle=waffle(), **{f"minutes{i}": times[n] for i, n in enumerate(ARTICLES)}, **{f"about{i}": html.escape(BY_NAME[n].line) + "." for i, n in enumerate(ARTICLES)},
        sigil=sigil(), raw=RAW, stopped=stopped(), sampletabs=tabs, samples=panels, fast=fast(), windows=windows(), proof=proof(), review=review(),
        guides="".join(f'<li><a href="docs/{n}"><b>{BY_NAME[n].short}</b><span>{BY_NAME[n].line}</span></a></li>' for n in FIRST)))

def check():
    """Every link inside the site that leads nowhere or takes a detour, and every page without exactly one title."""
    pages, broken = {}, []
    for folder, _, names in os.walk(OUT):
        for n in names:
            path = os.path.join(folder, n)
            pages[os.path.relpath(path, OUT).replace(os.sep, "/")] = open(path, encoding="utf-8").read() if n.endswith(".html") else ""
    ids = {page: set(re.findall(r'\bid="([^"]+)"', text)) for page, text in pages.items()}
    for page, text in pages.items():
        if text and text.count("<h1") != 1: broken.append(f"{page} has {text.count('<h1')} titles and not one")
        # An address in a program that a page shows is no link of the page.
        for target in re.findall(r'\b(?:href|src)="([^"]+)"', "".join(re.findall(r"<\w[^<>]*>", text))):
            if re.match(r"[a-z]+:", target): continue
            path, _, part = html.unescape(target).partition("#")
            if path.endswith(".html"): broken.append(f"{page}: {target} would be redirected. Leave out .html")
            # The page for what is not there is shown at any address, so its links begin at the root of the site.
            to = posixpath.normpath(posixpath.join(posixpath.dirname(page), path) if not path.startswith("/") else path[1:] or ".") if path else page
            to = next((t for t in ("index.html" if to == "." else to, to + ".html", to + "/index.html") if t in pages), None)
            if not to: broken.append(f"{page}: {target} is not there")
            elif part and part not in ids[to]: broken.append(f"{page}: {target} has no such heading")
    return broken

if __name__ == "__main__":
    main()
