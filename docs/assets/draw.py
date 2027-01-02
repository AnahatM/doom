#!/usr/bin/env python3
"""Draws every picture of the README and the guides, so that they share one set of colours and never drift
from the measurements.

    python3 docs/assets/draw.py

The charts read docs/compare/results-*.txt. Needs nothing but Python.
"""
import math, os, re
from xml.sax.saxutils import escape

HERE = os.path.dirname(os.path.abspath(__file__))
COMPARE = os.path.join(os.path.dirname(HERE), "compare")

# The colours of the project, dark to light.
NIGHT, MOSS, HEDGE, LEAF, FERN, LIME, GLARE = "#04140b", "#0a2613", "#1d4f27", "#2f8034", "#6fce0e", "#b4ff00", "#e6ff94"
TEXT, QUIET = "#f4ffe0", "#a3c791"
SANS = "ui-sans-serif,-apple-system,'Segoe UI',Helvetica,Arial,sans-serif"
MONO = "ui-monospace,SFMono-Regular,Consolas,'Liberation Mono',Menlo,monospace"

# Light. Every picture can fill with these: url(#lime) and so on.
SHADES = {"lime": ("0 0 1 1", [(0, "#f3ffb8"), (0.32, LIME), (0.72, "#5fe01c"), (1, "#0fb457")]), "flat": ("0 0 1 0", [(0, "#3fdc3a"), (0.45, "#a6fb10"), (1, "#ecff80")]),
          "ink": ("0 0 1 1", [(0, "#ffffff"), (0.55, TEXT), (1, LIME)]), "leaf": ("0 0 1 0", [(0, "#14522c"), (1, "#3fa03c")]), "panel": ("0 0 1 1", [(0, "#12401f"), (0.5, MOSS), (1, "#061a0e")]),
          "edge": ("0 0 1 1", [(0, LEAF), (0.3, HEDGE), (1, HEDGE)]), "left": ("0 0 0 1", [(0, "#f7ffc9"), (0.4, LIME), (1, "#17a83f")]), "right": ("0 0 0 1", [(0, "#8ee81a"), (1, "#0a6a34")]),
          "over_": ("0 0 1 1", [(0, "#eaff8c"), (0.5, LIME), (1, "#6be31b")]), "below": ("0 1 1 0", [(0, "#07502b"), (0.6, "#15a043"), (1, "#7be01b")]), "facet": ("0 0 1 1", [(0, "#ffffff"), (1, "#c8ff3d")]), "dark": ("0 1 1 0", [(0, "#043d22"), (1, "#23b04a")])}

def shade(name):
    axis, stops = SHADES[name]
    x1, y1, x2, y2 = axis.split()
    return f'<linearGradient id="{name}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">' + "".join(f'<stop offset="{at}" stop-color="{c}"/>' for at, c in stops) + "</linearGradient>"

def light():
    """The gradients and the glows. `glow` is for lines and marks, `bloom` for what should light up its surroundings."""
    made = "".join(map(shade, SHADES))
    made += (f'<radialGradient id="aura"><stop offset="0" stop-color="#58f03c" stop-opacity=".46"/><stop offset=".45" stop-color="#1fc24a" stop-opacity=".17"/><stop offset="1" stop-color="#1fc24a" stop-opacity="0"/></radialGradient>'
             '<radialGradient id="sun"><stop offset="0" stop-color="#fdffe6" stop-opacity=".9"/><stop offset="1" stop-color="#f3ffb8" stop-opacity="0"/></radialGradient>'
             # For words: the light stays behind them, so that they stay sharp.
             '<filter id="halo" x="-30%" y="-60%" width="160%" height="220%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="12" result="a"/><feComponentTransfer in="a" result="b"><feFuncA type="linear" slope=".3"/></feComponentTransfer>'
             '<feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter>')
    for name, near, far in (("glow", 1.2, 4), ("bloom", 3, 12), ("soft", 0.8, 3)):
        made += (f'<filter id="{name}" x="-60%" y="-60%" width="220%" height="220%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="{near}" result="a"/><feGaussianBlur in="SourceGraphic" stdDeviation="{far}" result="b"/>'
                 '<feMerge><feMergeNode in="b"/><feMergeNode in="a"/><feMergeNode in="SourceGraphic"/></feMerge></filter>')
    return f"<defs>{made}</defs>"

def aura(x, y, rx, ry, strength=1): return f'<ellipse cx="{x}" cy="{y}" rx="{rx}" ry="{ry}" fill="url(#aura)" opacity="{strength}"/>'

def text(x, y, s, size=14, fill=TEXT, weight=400, anchor="start", font=SANS, extra=""):
    return f'<text x="{x}" y="{y}" font-family="{font}" font-size="{size}" font-weight="{weight}" fill="{fill}" text-anchor="{anchor}"{extra}>{escape(s)}</text>'

def box(x, y, w, h, fill=MOSS, stroke=HEDGE, r=2):
    paint = {MOSS: "url(#panel)"}.get(fill, fill)
    return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{paint}" stroke="{stroke}"/>'

def save(name, w, h, title, *parts, ground=True):
    # The light comes from the upper left, and answers faintly from the lower right.
    back = (f'<clipPath id="sheet"><rect width="{w}" height="{h}" rx="4"/></clipPath><g clip-path="url(#sheet)"><rect width="{w}" height="{h}" fill="{NIGHT}"/>{aura(w * 0.1, 0, w * 0.5, h * 0.9, 0.62)}{aura(w, h, w * 0.42, h * 0.7, 0.36)}'
            f'<path d="M{w * 0.62:.0f} 0h26L{w * 0.62 - h * 0.35:.0f} {h}h-26z" fill="{LIME}" opacity=".035"/></g><rect x="0.75" y="0.75" width="{w - 1.5}" height="{h - 1.5}" rx="4" fill="none" stroke="url(#edge)" stroke-width="1.5"/>' if ground else "")
    parts = (light(), back, *parts)
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="{escape(title, {chr(34): "&quot;"})}"><title>{escape(title)}</title>{"".join(parts)}</svg>\n'
    with open(os.path.join(HERE, name), "w", encoding="utf-8", newline="\n") as fh: fh.write(svg)

def mark(x, y, size, stem=LIME, blade=LIME, light=GLARE, shade=FERN):
    """The symbol: a D that is a blade. The bar is the gate, the edge is the verdict."""
    return (f'<g transform="translate({x} {y}) scale({size / 100})">'
            f'<path d="M4 0L24 14V86L4 100z" fill="{stem}"/>'
            f'<path d="M29 17L58 0L100 50L58 100L29 83V62L52 72L72 50L52 28L29 38z" fill="{blade}"/>'
            f'<path d="M58 0L100 50H81z" fill="{light}"/><path d="M58 100L100 50H81z" fill="{shade}"/></g>')

def blade(x, y, size, glow="bloom"):
    """The symbol with light on it: every facet is turned a little differently."""
    return (f'<g transform="translate({x} {y}) scale({size / 100})"><g filter="url(#{glow})">'
            '<path d="M4 0L24 14V86L4 100z" fill="url(#left)"/><path d="M15 7.700L24 14V86L15 92.300z" fill="url(#right)"/>'
            '<path d="M29 17L58 0L81 50H72L52 28L29 38z" fill="url(#over_)"/><path d="M29 83L58 100L81 50H72L52 72L29 62z" fill="url(#below)"/>'
            '<path d="M58 0L100 50H81z" fill="url(#facet)"/><path d="M58 100L100 50H81z" fill="url(#dark)"/></g>'
            '<path d="M4 0L24 14M29 17L58 0L100 50" fill="none" stroke="#fff" stroke-width=".9" stroke-opacity=".85"/></g>')

def word(x, y, h, fill=TEXT):
    """"doom" from the straight edges and angles of the blade, all on the line `y`. Drawn as shapes, so that it looks the
    same whatever fonts the reader has. `h` is the height of an o; the stem of the d is as tall as a mark of h / 0.7."""
    o = "M0 35L20 0H58L78 35L58 70H20zM21 35L31 53H47L57 35L47 17H31z"
    d = "M50-30L69-17V70H20L0 35L20 0H50zM50 17H31L21 35L31 53H50z"
    m = "M0 0H40L52 13L64 0H88L104 19V70H85V26L78 17H71L61.500 28V70H42.500V28L33 17H19V70H0z"
    letters = "".join(f'<path transform="translate({at} 0)" d="{shape}"/>' for at, shape in ((0, d), (79, o), (166, o), (254, m)))
    return f'<g transform="translate({x} {y - h:.2f}) scale({h / 70:.4f})" fill="{fill}" fill-rule="evenodd">{letters}</g>'

def logo():
    tile = "M0 0H128V128H0z"
    save("logo.svg", 128, 128, "Doom", f'<clipPath id="t"><path d="{tile}"/></clipPath><g clip-path="url(#t)"><path d="{tile}" fill="url(#panel)"/>{aura(70, 60, 80, 80, 0.8)}</g>', blade(20, 20, 88, "glow"),
         f'<path d="M.75 .75H127.250V127.250H.75z" fill="none" stroke="url(#edge)" stroke-width="1.5"/>', ground=False)
    save("logo-lime.svg", 128, 128, "Doom", f'<path d="{tile}" fill="url(#lime)"/>', mark(20, 20, 88, NIGHT, NIGHT, "#1d4f27", "#000"), ground=False)

def big():
    save("blade.svg", 640, 640, "", aura(320, 320, 318, 318, 0.9), blade(130, 100, 440, "soft"), ground=False)

def beam(x, w, h, lean, fill, opacity=1, blur=""):
    """A band of light that leans like the edge of the blade."""
    return f'<path d="M{x} 0h{w}L{x + w - lean} {h}h{-w}z" fill="{fill}" opacity="{opacity}"{blur}/>'

def banner():
    w, h, lean = 1280, 420, 148
    code = [("db.query(\"... WHERE name = '{name}'\")", "bound as a value"), ("respond(html(\"<h1>{name}</h1>\"))", "escaped"),
            ("print(\"debug: key is {key}\")", "[REDACTED]"), ("net.send(input(\"host\"), key)", "does not compile")]
    rows = "".join(text(806, 128 + i * 54, a, 15, TEXT, font=MONO) + text(806, 150 + i * 54, b, 14, "url(#flat)", 700, font=MONO) for i, (a, b) in enumerate(code))
    soft = ' filter="url(#bloom)"'
    # Chips of light that the cut throws off. The numbers are fixed, so that the picture is the same every time.
    chips = "".join(f'<path d="M{x} {y}l{d} {-d * 1.6}l{d * 0.7} {d * 1.1}z" fill="url(#facet)" opacity="{o}"/>' for x, y, d, o in
                    ((612, 78, 7, .9), (652, 40, 4, .7), (590, 148, 4, .6), (548, 226, 6, .8), (566, 300, 4, .6), (520, 352, 8, .9), (500, 262, 3, .5), (634, 128, 3, .7), (470, 392, 5, .5)))
    save("banner.svg", w, h, "Doom, the programming language with built-in security. Insecure code is doomed.",
         f'<clipPath id="c"><path d="M0 0H1280V420H0z"/></clipPath><g clip-path="url(#c)"><rect width="{w}" height="{h}" fill="{NIGHT}"/>',
         aura(150, 120, 460, 330, 0.75), aura(560, 430, 420, 200, 0.6),
         f'<path d="M838 0H1280V420H690z" fill="url(#lime)"/><clipPath id="slab"><path d="M838 0H1280V420H690z"/></clipPath><ellipse cx="900" cy="20" rx="420" ry="300" fill="url(#sun)" clip-path="url(#slab)"/>{beam(1150, 60, h, lean, "#fff", 0.16)}{beam(1230, 18, h, lean, "#fff", 0.2)}',
         beam(790, 26, h, lean, "url(#lime)", 1, soft), beam(800, 5, h, lean, "#fff", 0.95), beam(752, 9, h, lean, "#3fe04a", 0.9, soft), beam(724, 3, h, lean, LIME, 0.6), chips, "</g>",
         f'<path d="M776 82H1236V338H776z" fill="#020b06" opacity=".55" filter="url(#bloom)"/><path d="M776 82H1236V338H776z" fill="#04140b" fill-opacity=".94" stroke="url(#facet)" stroke-width="1.5"/>', rows,
         blade(64, 84, 118), f'<g filter="url(#halo)">{word(202, 202, 82.6, "url(#wordmark)")}</g>',
         f'<linearGradient id="wordmark" gradientUnits="userSpaceOnUse" x1="0" y1="-30" x2="356" y2="90"><stop stop-color="#fff"/><stop offset=".6" stop-color="{TEXT}"/><stop offset="1" stop-color="{LIME}"/></linearGradient>',
         text(64, 278, "Insecure code", 44, "#fff", 900), f'<g filter="url(#halo)">{text(64, 322, "is doomed.", 44, "url(#flat)", 900)}</g>',
         text(64, 362, "Built-in security, enforced at the machine level.", 18, QUIET),
         f'<path d="M1 1H1279V419H1z" fill="none" stroke="url(#edge)" stroke-width="2"/>', ground=False)

def pipeline():
    w, h = 1080, 392
    def stage(x, name, file, does, codes):
        return box(x, 92, 216, 208, MOSS, LEAF) + text(x + 20, 126, name, 20, LIME, 700) + text(x + 20, 148, file, 13, QUIET, font=MONO) + \
            "".join(text(x + 20, 180 + i * 22, d, 14) for i, d in enumerate(does)) + text(x + 20, 284, codes, 13, GLARE, 600, font=MONO)
    arrow = lambda x, label: f'<path d="M{x} 196h32m-7-7l7 7-7 7" fill="none" stroke="{LIME}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" filter="url(#glow)"/>' + text(x + 16, 180, label, 12, QUIET, anchor="middle", font=MONO)
    save("pipeline.svg", w, h, "How a program gets from source to its effects: source, compiler, judge, runtime. The judge and runtime are the trusted base.",
         text(36, 46, "Every program is judged three times", 20, "#fff", 700), text(36, 68, "Each stage distrusts the one before it. Only the judge and the runtime have to be right.", 14, QUIET),
         stage(36, "Source", "app.doom", ["Ordinary code.", "No security logic,", "no annotations."], ""), arrow(258, ""),
         stage(300, "Compiler", "doom build", ["Repairs what is safe", "to repair. Refuses", "every known flaw."], "error[B0xx]"), arrow(519, ""),
         f'<rect x="556" y="80" width="500" height="282" rx="2" fill="url(#aura)" fill-opacity=".55" stroke="{LIME}" stroke-dasharray="6 6" stroke-opacity=".8"/>',
         stage(564, "Judge", "app.doomed", ["Checks seal, stack,", "jumps, capabilities", "and signature."], "failed[J0xx]"), arrow(786, ""),
         stage(828, "Runtime", "doom run", ["Labels every value,", "checks every effect,", "stops on doubt."], "DOOMED[R0xx]"),
         text(804, 336, "trusted base: small, no unsafe code, does not trust the compiler", 14, LIME, 600, "middle"),
         text(36, 336, "Only sealed artifacts run. Source never does.", 14, QUIET))

def crates():
    w, h = 1080, 356
    def crate(x, y, name, does, mine=False):
        return box(x, y, 268, 72, NIGHT if mine else MOSS, LIME if mine else LEAF) + text(x + 18, y + 31, name, 16, LIME, 700, font=MONO) + text(x + 18, y + 54, does, 13)
    line = lambda d: f'<path d="{d}" fill="none" stroke="{FERN}" stroke-width="2.5"/>'
    tip = lambda x, y: f'<path d="M{x} {y}l-9-5v10z" fill="{FERN}"/>'
    save("crates.svg", w, h, "The crates: doom-cli uses doom-check and the runtime. doom-check uses doom-syntax and doom-code. The runtime uses the judge, and both use doom-code. Neither uses the parser or the checker.",
         f'<rect x="372" y="196" width="336" height="124" rx="2" fill="{MOSS}" stroke="{LIME}" stroke-dasharray="6 6"/>' , text(406, 224, "trusted base", 14, LIME, 700),
         line("M304 148H350V82H397"), tip(406, 82), line("M304 172H350V270H397"), tip(406, 270), line("M674 82H766"), tip(776, 82), line("M674 92H738V176H766"), tip(776, 176), line("M540 306V334H900V221"), f'<path d="M900 212l-5 9h10z" fill="{FERN}"/>',
         crate(36, 124, "doom-cli", "the doom command"), crate(406, 46, "doom-check", "types, labels, flaws"), crate(776, 46, "doom-syntax", "lexer, parser, formatter"),
         crate(776, 140, "doom-code", "bytecode, SQL, HTML and URL rules"), crate(406, 234, "doom-vm, doom-judge", "runtime and artifact verifier", True))

def server():
    w, h = 1080, 372
    line = lambda d: f'<path d="{d}" fill="none" stroke="{FERN}" stroke-width="2.5"/>'
    tip = lambda x, y: f'<path d="M{x} {y}l-9-5v10z" fill="{FERN}"/>'
    def part(x, y, wide, high, name, *does):
        return box(x, y, wide, high, MOSS, LEAF) + text(x + 18, y + 30, name, 16, LIME, 700) + "".join(text(x + 18, y + 54 + i * 20, d, 13) for i, d in enumerate(does))
    # Three cards behind each other stand for up to eight workers.
    workers = "".join(box(560 + i * 8, 206 + i * 8, 250, 96, MOSS, LEAF) for i in (2, 1)) + part(560, 206, 250, 96, "Up to 8 workers", "GET and HEAD, side by side.", "Cannot change anything.")
    save("server.svg", w, h, "A server: connections are read by threads. Requests that change something, log-ins and jobs go to one machine, one after the other. GET requests go to up to eight workers side by side. The database lets all of them read while one changes it.",
         text(36, 46, "One thing changes at a time, and everybody can read", 20, "#fff", 700),
         part(36, 134, 200, 96, "Visitors", "Up to 64 connections,", "read and checked first."),
         line("M236 172H262V124H277"), tip(286, 124), line("M236 192H262V254H277"), tip(286, 254),
         part(286, 92, 210, 64, "Changes", "POST, log-ins, jobs"), part(286, 222, 210, 64, "Pages", "GET and HEAD"),
         line("M496 124H551"), tip(560, 124), line("M496 254H551"), tip(560, 254),
         part(560, 76, 250, 96, "The first machine", "One after the other, each", "all or nothing."), workers,
         line("M810 124H846V172H859"), tip(868, 172), line("M826 254H846V212H859"), tip(868, 212),
         part(868, 134, 176, 110, "Database", "Each request sees", "one state from its", "beginning to its end."),
         text(36, 344, "Shared by all of them: sessions, counts of wrong passwords, memory, files on their way, the log.", 14, QUIET))

def labels():
    w, h = 1080, 330
    rows = [("U", "untrusted", "input, requests, files, answers of servers", "SQL text, a program name, a server name, a redirect"),
            ("S", "secret", "secret(\"KEY\"), passwords and tokens from outside", "a page, a file, a query, the network, any decision"),
            ("P", "personal", "a request of somebody who signed in", "a query that does not say whose data it wants"),
            ("N", "number", "the counting key of a table", "links, forms and JSON that lead to a record")]
    out = [text(36, 46, "Where a value comes from decides where it may go", 20, "#fff", 700), text(36, 80, "label", 13, QUIET), text(250, 80, "comes from", 13, QUIET), text(640, 80, "never reaches", 13, QUIET)]
    for i, (k, name, source, sink) in enumerate(rows):
        y = 94 + i * 54
        out += [box(36, y, 1008, 44, MOSS, HEDGE), f'<circle cx="62" cy="{y + 22}" r="13" fill="url(#lime)" filter="url(#glow)"/>', text(62, y + 27, k, 14, NIGHT, 800, "middle"),
                text(86, y + 27, name, 15, LIME, 700), text(250, y + 27, source, 14), text(640, y + 27, sink, 14)]
    save("labels.svg", w, h, "The labels that values carry, where they come from and what they never reach", *out)

def flaws():
    """How many of the 20 flaws each language stopped. Doom stands above the others, in a row of its own."""
    got, language = {}, None
    for line in open(os.path.join(COMPARE, "results-flaws.txt"), encoding="utf-8"):
        if line.startswith("=="): language = line.split()[1]; got[language] = []
        elif not line.startswith(" ") and line.strip(): got[language].append(not line[10:].startswith("THROUGH"))
    if any(len(v) != 20 for v in got.values()): raise SystemExit("results-flaws.txt does not have 20 flaws for each language")
    rows = sorted(got.items(), key=lambda kv: -sum(kv[1]))
    if rows[0][0] != "Doom": raise SystemExit("Doom is not the language that stopped the most flaws: this picture needs another form")
    bar = lambda x, y, high, fill, edge="none": f'<path d="M{x + 8} {y}h38l-8 {high}h-38z" fill="{fill}" stroke="{edge}"/>'
    w, left, unit, first, step = 1080, 130, 42, 98, 38
    h = first + 88 + step * (len(rows) - 1) + 20
    out = [text(36, 46, "Flaws stopped, of 20", 20, "#fff", 700), text(36, 70, "The same 20 mistakes in each language, built with default settings and then attacked. More is better.", 14, QUIET),
           text(left - 16, first + 36, "Doom", 21, LIME, 800, "end"), *(bar(left + j * unit, first, 54, "url(#lime)") for j in range(20)), text(left + 20 * unit + 18, first + 37, "20", 32, LIME, 800)]
    for i, (name, stopped) in enumerate(rows[1:]):
        y, n = first + 84 + i * step, sum(stopped)
        out += [text(left - 16, y + 17, name, 15, QUIET, 500, "end"), *(bar(left + j * unit, y, 24, "#4c7a55" if j < n else "none", "none" if j < n else "#173b22") for j in range(20)), text(left + 20 * unit + 18, y + 18, str(n), 16, TEXT, 600)]
    save("flaws.svg", w, h, "Flaws stopped, of 20: " + ", ".join(f"{k} {sum(v)}" for k, v in rows), *out)

def speed():
    """Five panels, each with the fastest language first, so that one sees where Doom lands."""
    lines = open(os.path.join(COMPARE, "results-speed.txt"), encoding="utf-8").read().splitlines()
    names = lines[1].split()[1:]
    tasks = {l.split()[0]: dict(sorted(zip(names, map(float, l.split()[1:])), key=lambda kv: kv[1])) for l in lines[2:7]}
    about = {"hello": "Start and print", "fib": "7 million calls", "collatz": "Arithmetic in loops", "page": "200 pages of HTML", "data": "20,000 SQL statements"}
    w, h, pw = 1080, 340, 200
    out = [text(36, 46, "Time for five small tasks, in ms", 20, "#fff", 700), text(36, 70, "The fastest first. Processor time of the whole process with start-up, median. Each panel has its own scale.", 14, QUIET)]
    for i, (task, times) in enumerate(tasks.items()):
        x, most = 36 + i * (pw + 4), max(times.values())
        out += [text(x, 112, about[task], 14.5, "#fff", 650)]
        for j, (name, ms) in enumerate(times.items()):
            y, mine = 126 + j * 27, name == "Doom"
            length = max(2, ms / most * 82)
            out += [text(x + 50, y + 13, name, 12.5 if mine else 12, LIME if mine else QUIET, 800 if mine else 400, "end"),
                    f'<rect x="{x + 58}" y="{y}" width="{length:.1f}" height="17" rx="1" fill="{"url(#flat)" if mine else "#4c7a55"}"/>',
                    text(round(x + 64 + length, 1), y + 13, f"{ms:.0f}", 12.5 if mine else 12, LIME if mine else TEXT, 800 if mine else 400)]
    save("speed.svg", w, h, "Milliseconds for five tasks, the fastest first. " + ". ".join(f"{about[t]}: " + ", ".join(f"{k} {v:.0f}" for k, v in x.items()) for t, x in tasks.items()), *out)

def badges():
    """For the READMEs of programs that passed."""
    for name, says in (("judged", "judged by"), ("sealed", "sealed with")):
        left = 78 if name == "judged" else 90
        w, h = left + 78, 28
        save(f"{name}.svg", w, h, says + " Doom", f'<rect width="{w}" height="{h}" fill="{NIGHT}"/><rect x="{left}" width="78" height="{h}" fill="{LIME}"/>',
             text(left / 2, 18.5, says, 12, TEXT, 600, "middle"), f'<g transform="translate({left + 9} 7)">{mark(0, 0, 14, NIGHT, NIGHT, HEDGE, "#000")}{word(17, 14, 9.8, NIGHT)}</g>', ground=False)

def terminal(name, title, lines):
    """A terminal window. A line is a list of (text, colour)."""
    w, size, step = 1080, 14, 21
    h = 62 + step * len(lines) + 14
    out = [f'<rect x="1.5" y="1.5" width="{w - 3}" height="42" fill="{LIME}" fill-opacity=".08"/>', *(f'<circle cx="{26 + 20 * i}" cy="23" r="6" fill="{c}"/>' for i, c in enumerate((LEAF, FERN, LIME))), text(w / 2, 28, title, 13, QUIET, anchor="middle", font=MONO)]
    for i, line in enumerate(lines):
        spans = "".join(f'<tspan fill="{c}">{escape(s)}</tspan>' for s, c in line)
        out.append(f'<text x="28" y="{72 + i * step}" font-family="{MONO}" font-size="{size}" xml:space="preserve">{spans}</text>')
    save(name, w, h, title + ": " + " ".join("".join(s for s, _ in l) for l in lines), *out)

def attack():
    rows = [("SQL injection: name = x' OR '1'='1", "bound as a value: 0 matches"), ("Path traversal: page = ../private.txt", "DOOMED[R021]"),
            ("Secret to the network, SSRF, undeclared effects", "7 build errors, no artifact"), ("Changing the server inside the artifact", "judgment failed[J002]"),
            ("Bytecode written by hand that runs input as SQL", "DOOMED[R031] by the runtime"), ("Form sent by another web site (CSRF)", "HTTP 403, before any code runs"),
            ("Forgetting to ask whose note it is (IDOR)", "error[B035], no artifact"), ("Bob opens the address of Ann's note", "HTTP 404, like a note that does not exist")]
    lines = [[("$ ", LIME), ("python3 examples/attack.py", TEXT)], [("", TEXT)]]
    lines += [[("  stopped  ", LIME), (f"{a:<50}", TEXT), (b, QUIET)] for a, b in rows]
    lines += [[("  ... 16 more", QUIET)], [("", TEXT)], [("24 of 24 attacks stopped", "url(#flat)")]]
    terminal("attack.svg", "examples/attack.py", lines)

# The kinds of files: fill and edge of the page, in full and where a page has 16 to 24 pixels. The edge keeps a dark
# page visible on a dark ground, and a light page on a light one.
FILES = {"source": ("Doom source file", "url(#panel)", "url(#lime)", NIGHT, "#8fe000"), "sealed": ("Sealed Doom program", "url(#lime)", "#0b6b2c", LIME, "#0b6b2c"),
         "project": ("Doom project file", "url(#leaf)", "url(#over_)", LEAF, "#8fe000"), "key": ("Doom key", TEXT, LEAF, TEXT, LEAF)}

def file_icon(kind):
    """A file with one cut corner, in a square of 256."""
    title, fill, edge, *_ = FILES[kind]
    draw = {"source": mark(76, 88, 108),
            "sealed": mark(70, 66, 100, NIGHT, NIGHT, HEDGE, "#000") + f'<path d="M160 152H196L222 178V214L196 240H160L134 214V178z" fill="{NIGHT}" stroke="{LIME}" stroke-width="7"/><path d="M156 196L172 212L202 180" fill="none" stroke="{LIME}" stroke-width="13"/>',
            "project": mark(74, 56, 62, TEXT, TEXT, "#fff", GLARE) + f'<path d="M74 144H182M74 174H158M74 204H174" fill="none" stroke="{TEXT}" stroke-width="13"/>',
            "key": f'<path d="M110 58H146L172 84V112L146 138H110L84 112V84zM118 80L106 92V104L118 116H138L150 104V92L138 80z" fill="{HEDGE}" fill-rule="evenodd"/><path d="M118 136H138V220H118zM138 164H166V182H138zM138 198H158V216H138z" fill="{HEDGE}"/>'}[kind]
    corner = {"source": LIME, "sealed": NIGHT, "project": GLARE, "key": LEAF}[kind]
    used = "".join(shade(name) for name in SHADES if f"#{name})" in fill + edge)
    return svg_file(256, title, f"<defs>{used}</defs>" * bool(used), f'<path d="M44 12H156L212 68V244H44z" fill="{fill}" stroke="{edge}" stroke-width="10"/><path d="M156 12L212 68H156z" fill="{corner}"/>', draw)

def small_icon(kind, size=16):
    """The same with less in it. Every straight edge lies on whole pixels, so that it stays sharp."""
    at = lambda v: round(v * size / 16)
    def shape(fill, *corners): return f'<path d="M{"L".join(f"{x} {y}" for x, y in corners)}z" fill="{fill}"/>'
    def bar(fill, x, y, w, h): return f'<path d="M{x} {y}h{w}v{h}h-{w}z" fill="{fill}"/>'
    def small_mark(y, h, fill):
        bow = ((7, 0), (9, 0), (12, h / 2), (9, h), (7, h), (7, h - 2), (8, h - 2), (10, h / 2), (8, 2), (7, 2))
        return bar(fill, at(4), at(y), at(2), at(h)) + shape(fill, *((at(x), at(y) + at(up)) for x, up in bow))
    def small_key(x, y):
        ring, wall = at(6), size // 8
        hole, left, below = ring - 2 * wall, x + (ring - wall) // 2, y + ring
        return (f'<path d="M{x} {y}h{ring}v{ring}h-{ring}zM{x + wall} {y + wall}v{hole}h{hole}v-{hole}z" fill="{HEDGE}"/>' + bar(HEDGE, left, below, wall, at(5)) +
                bar(HEDGE, left + wall, below + at(1), at(2), at(1)) + bar(HEDGE, left + wall, below + 3 * at(1), at(2), at(1)))
    def small_seal(x, y, w): return bar(NIGHT, x + 1, y, w - 2, w) + bar(NIGHT, x, y + 1, w, w - 2)
    title, _, _, fill, edge = FILES[kind]
    x, w, cut, seal = at(2), at(12), at(4), at(4)
    draw = {"source": lambda: small_mark(5, 8, LIME),
            "sealed": lambda: small_mark(3, 6, NIGHT) + small_seal(x + w - seal - 2, size - seal - 2, seal),
            "project": lambda: "".join(bar(TEXT, at(5), at(y), at(length), at(1.6)) for y, length in ((5, 4), (8, 6), (11, 5))),
            "key": lambda: small_key(at(4), at(3))}[kind]()
    # The edge is one pixel wide in every size.
    page = f'<path d="M{x} 0H{x + w - cut}L{x + w} {cut}V{size}H{x}z" fill="{edge}"/><path d="M{x + 1} 1H{x + w - cut}V{cut}H{x + w - 1}V{size - 1}H{x + 1}z" fill="{fill}"/>'
    return svg_file(size, title, page, draw)

def svg_file(size, title, *parts):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" width="{size}" height="{size}" role="img" aria-label="{title}"><title>{title}</title>{"".join(parts)}</svg>\n'

def files():
    """docs/assets/pixels.py makes the PNG and ICO files from the same drawings."""
    os.makedirs(os.path.join(HERE, "icons"), exist_ok=True)
    for kind in FILES:
        for name, svg in ((kind, file_icon(kind)), (f"{kind}-small", small_icon(kind))):
            with open(os.path.join(HERE, "icons", name + ".svg"), "w", encoding="utf-8", newline="\n") as fh: fh.write(svg)

if __name__ == "__main__":
    for draw in (logo, big, banner, pipeline, crates, server, labels, flaws, speed, attack, badges, files): draw()
