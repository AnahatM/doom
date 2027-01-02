"""The landing page. Its text is in index.html, and everything in it that can be counted, built or run is made here."""
import art, html, json, math, os, re, subprocess, sys, tempfile
import examples, seo
from common import AUTHOR, HERE, REPO, command, fill, read, repository, write
from gems import stone
from icons import icon
from pages import BY_NAME, FIRST
from reference import CODES
from shell import signs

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

def shown(text):
    """A command and its answer. Lines of a remark stay quiet."""
    return "".join(f'<span class="{"note" if line.startswith("#") else "asks"}">{html.escape(line)}</span>\n' for line in text.splitlines())

def samples():
    """Short programs in tabs, each beside what it answered when this page was built."""
    tabs, panels = "", ""
    for i, (title, says, sign, source, runs, more) in enumerate(examples.samples()):
        answers = "".join(f'<pre tabindex="0"><code class="typed">{shown(asked)}</code><samp>{html.escape(answer)}</samp></pre>' for asked, answer in runs)
        tabs += f'<button type="button" role="tab" id="sample-{i}" aria-controls="panel-{i}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}>{stone(sign)}{html.escape(title)}</button>'
        panels += (f'<div role="tabpanel" id="panel-{i}" aria-labelledby="sample-{i}"{"" if i == 0 else " hidden"}><p>{html.escape(says)}</p><div class="sheet"><pre class="source" tabindex="0"><code class="doom">{html.escape(source.rstrip())}</code></pre>'
                   f'<div class="answers">{answers}<a href="{more}">How it works{icon("arrow")}</a></div></div></div>')
    return tabs, panels

def arsenal():
    """The same programs for the landing page: what each is, and its source."""
    tabs, panels = "", ""
    for i, (title, says, sign, source, *_) in enumerate(examples.samples()):
        tabs += f'<button type="button" role="tab" id="sample-{i}" aria-controls="panel-{i}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}>{stone(sign)}{html.escape(title)}</button>'
        panels += f'<div role="tabpanel" id="panel-{i}" aria-labelledby="sample-{i}"{"" if i == 0 else " hidden"}><p>{html.escape(says)}</p><pre class="tablet always-dark" tabindex="0"><code class="doom">{html.escape(source.rstrip())}</code></pre></div>'
    return tabs, panels

def round_():
    """One real round between an agent, the compiler and a person, as five steps in one place."""
    e, made = html.escape, examples.loop()
    source, last = made["first"].splitlines(), made["last"].splitlines()
    at = [f["line"] for f in made["found"]]
    numbered = lambda lines, marks=(), look="wrong": "".join(f'<span class="line{f" {look}" if n in marks else ""}" data-n="{n}">{e(line) or " "}</span>' for n, line in lines)
    # The two handlers, which is where the mistakes are.
    part = range(at[0] - 2, at[1] + 2)
    # The answer of the command without the parts that repeat, laid out so that it can be read at once.
    found = ",\n".join(f'  {{ "line": {f["line"]}, "code": "{f["code"]}",\n    "message": {json.dumps(f["message"].split(";")[0])},\n    ' + (f'"edits": [{{ "new": {json.dumps(f["edits"][0]["new"])} }}]' if "edits" in f else f'"fix": {json.dumps(f["fix"].split(", where")[0])}') + " }" for f in made["found"])
    answer = '{ "ok": false, "findings": [\n' + found + "\n] }"
    repaired = [source[n - 1] if n != at[0] else source[n - 1].replace(made["found"][0]["edits"][0]["old"], made["found"][0]["edits"][0]["new"]) for n in part]
    clean = json.dumps({"ok": made["ok"]["ok"], "findings": made["ok"]["findings"]})
    steps = [
        ("The agent writes", "A product page and a list of orders. Both work. One can be injected, and the other shows the orders of everybody.", "shop.doom", f'<code class="doom numbered">{numbered((n, source[n - 1]) for n in part)}</code>'),
        ("The compiler refuses", "Both mistakes come at once, each with its line, its reason and its fix. The agent reads them as data.", "doom check --json", f'<code class="data wraps">{e(answer)}</code>'),
        ("One is repaired", "It has one right answer: the name becomes a value of the query. A repair never adds a permission.", "doom check --fix", f'<code class="doom numbered">{numbered(zip(part, repaired), [at[0]], "mended")}</code><samp>fixed[{made["found"][0]["code"]}] in line {at[0]}. {made["found"][1]["code"]} in line {at[1]} is still open.</samp>'),
        ("One is a decision", "Whose orders are these? The agent has to say it, or there is no program.", "shop.doom", f'<code class="doom numbered">{numbered(((n, last[n - 1]) for n in part), [at[1]], "mended")}</code><samp>$ doom check --json\n{e(clean)}</samp>'),
        ("You read the review", "Which pages there are, who may open them, and what the program may touch. In the next version only what changed.", "doom review", f'<samp>{e(made["review"].partition("\n\nWhat each module may do")[0].strip())}</samp>'),
    ]
    tabs = "".join(f'<button type="button" role="tab" id="step-{i}" aria-controls="shown-{i}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}><i>{i + 1}</i><b>{title}</b><span>{says}</span></button>' for i, (title, says, *_) in enumerate(steps))
    panels = "".join(f'<div role="tabpanel" id="shown-{i}" aria-labelledby="step-{i}"{"" if i == 0 else " hidden"}><figure class="code"><figcaption>{what}</figcaption><pre tabindex="0">{shows}</pre></figure></div>' for i, (*_, what, shows) in enumerate(steps))
    return f'<div class="steps" role="tablist" aria-orientation="vertical" aria-label="One round">{tabs}</div><div class="screens">{panels}</div>'

# What somebody gets, in a sentence that needs no knowledge, how it is meant, the word of Doom for it, and where it is proven. All of it
# holds for the version that is public. The first six are on the landing page.
BENEFITS = [
    ("A visitor’s text stays text.", "Whatever somebody types into a form, it never runs as SQL, as HTML or as a command.", "untrusted", "B020", "docs/errors#b020"),
    ("Your keys stay yours.", "A key never reaches a page, a log or a stranger’s server. Printed, it reads [REDACTED].", "secret", "B030", "docs/errors#b030"),
    ("Nobody opens somebody else’s order.", "A page that looks up a record and forgets whose it is does not compile.", "refused", "B035", "docs/errors#b035"),
    ("A program asks before it touches anything.", "It lists the files, servers and keys that it needs. Everything else is out of reach.", "Doomfile", "B010", "docs/errors#b010"),
    ("An attack ends in the middle.", "What shows only while a program runs is stopped before it does harm, and the server goes on.", "doomed", "R031", "docs/errors#r031"),
    ("Your agent gets the fix with the error.", "Every mistake comes at once, with its line, its reason and what to write instead.", "swift judgment", "For agents", "agents"),
    ("A finished program cannot be changed.", "Change one byte of it, and it never starts again.", "sealed", "J002", "docs/errors#j002"),
    ("Even the compiler is checked.", "A second part of Doom reads the finished program before it may run, and trusts nobody.", "judge", "Guarantee G7", "security#g7"),
    ("Every repair is on record.", "What the compiler corrected is written down, line by line, inside the program.", "verdict", "The lexicon", "docs/lexicon"),
    ("There is no off switch.", "No flag, comment or setting turns a check off: not for you, not for an agent, not for us.", "no appeal", "Security model", "docs/security"),
]

def benefits(some):
    return "".join(f'<li><h3>{says}</h3><p>{how}</p><span class="term">In Doom: <b>{word}</b>. <a href="{to}">{proof}</a></span></li>' for says, how, word, proof, to in some)

def bar(part, look=""):
    """A bar whose length is a share of its width. The length stands in the picture, so the page needs no style of its own."""
    return f'<svg class="length{look}" viewBox="0 0 100 1" preserveAspectRatio="none" aria-hidden="true"><rect width="{part * 100:.1f}" height="1"/></svg>'

def windows():
    """Three apps, each as it looks on a large and on a small screen. The one in front comes first."""
    shown = (("ledger", "An invoice in Ledger, with its lines, the tax and the amount to pay"), ("helpdesk", "A ticket in Helpdesk, with a picture that a visitor sent and the answer"), ("watchtower", "Watchtower: six suspects, the attacks of each hour and what they tried"))
    return "".join(f'<picture data-at="{i}"><source media="(max-width: 42rem)" srcset="apps/{name}-phone.webp" width="480" height="935"><img src="apps/{name}.webp" alt="{says}" width="1280" height="824" loading="lazy" decoding="async"></picture>' for i, (name, says) in enumerate(shown))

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

TASKS = {"hello": "Start and print", "fib": "7 million calls", "collatz": "Arithmetic in loops", "data": "20,000 SQL statements", "page": "200 pages of HTML"}

def measured():
    """The stored times, if they are those of this version."""
    found = json.loads(read("docs/measured.json"))
    if f'version = "{found["tasks"]["version"]}"' not in read("Cargo.toml"): sys.exit("docs/measured.json has the times of another version. Measure again: CONTRIBUTING.md says how")
    return found

def ahead():
    """In how many of the five tasks Doom is faster than Python, in words."""
    tasks = measured()["tasks"]
    return {5: "all five", 4: "four of five", 3: "three of five", 2: "two of five"}[sum(tasks[t]["Doom"] < tasks[t]["Python"] for t in TASKS)]

def beside(times):
    """[what the time of Doom is beside the one of Python, whether it is behind]."""
    part = times["Python"] / times["Doom"]
    return (f"{part:.1f} times as fast" if part > 1.03 else f"{1 / part - 1:.0%} slower" if part < 0.97 else "as fast"), part <= 1.03

def fast():
    """Doom beside Python in all five tasks, also where it is slower."""
    tasks, made = measured()["tasks"], ""
    for task, says in TASKS.items():
        doom, python = tasks[task]["Doom"], tasks[task]["Python"]
        word, behind = beside(tasks[task])
        made += f'<li><span>{says}</span>{bar(doom / max(doom, python), " lit")}<b{" class=behind" if behind else ""}>{word}</b></li>'
    return f'<ul class="race duel">{made}</ul>'

def races():
    """Every task in every language."""
    tasks, groups = measured()["tasks"], ""
    for task, says in TASKS.items():
        most, rows = max(tasks[task].values()), ""
        for language, time in sorted(tasks[task].items(), key=lambda r: r[1]):
            rows += f'<li{" class=own" if language == "Doom" else ""}><span>{html.escape(language)}</span>{bar(time / most)}<b>{time:.0f} ms</b></li>'
        word, behind = beside(tasks[task])
        groups += f'<div><h2>{says}</h2><p{" class=behind" if behind else ""}>{word}{" as Python" if "as fast" in word else " than Python"}</p><ul class="race">{rows}</ul></div>'
    return f'{groups}<p class="how">Processor time with start-up, median of {tasks["rounds"]} rounds, on {html.escape(tasks["computer"].replace(" AMD64", "").replace(",", " with"))}. Shorter is better.</p>'

def track():
    """One task at a time, for a race at its true ratio (race.js)."""
    tasks, tabs, panels = measured()["tasks"], "", ""
    for i, (task, says) in enumerate(TASKS.items()):
        most = max(tasks[task].values())
        rows = "".join(f'<li{" class=own" if l == "Doom" else ""} data-time="{t}"><span>{html.escape(l)}</span>{bar(t / most)}<b>{t:.0f} ms</b></li>' for l, t in sorted(tasks[task].items(), key=lambda r: r[1]))
        word, behind = beside(tasks[task])
        tabs += f'<button type="button" role="tab" id="task-{task}" aria-controls="lane-{task}" aria-selected="{str(i == 1).lower()}"{"" if i == 1 else " tabindex=-1"}>{says}</button>'
        panels += f'<div role="tabpanel" id="lane-{task}" aria-labelledby="task-{task}"{"" if i == 1 else " hidden"}><p class="verdict-of {"is-repaired" if behind else "is-sealed"}"><b>{word}</b> {"as Python" if "as fast" in word else "than Python"}</p><ul class="race lanes">{rows}</ul></div>'
    return f'<div class="track glass"><div class="tabs" role="tablist" aria-label="Tasks">{tabs}</div>{panels}<p class="how"><button type="button" class="button deep small scripted" data-race>Race again</button><span>The bars run four times slower than the programs did. Shorter is better.</span></p></div>'

def timed():
    tasks = measured()["tasks"]
    return f'Processor time with start-up, median of {tasks["rounds"]} rounds, on {html.escape(tasks["computer"].replace(" AMD64", "").replace(",", " with"))}.'

def building():
    """Milliseconds to build and to judge a program, by its number of lines."""
    builds, small, large = measured()["builds"], "145", "21005"
    return "".join(f"<li><b>{n}<span>{unit}</span></b><p>{says}</p></li>" for n, unit, says in (
        (f"{builds[small][0]:.0f}", "ms", "to build a program of 145 lines"), (f"{builds[large][0] / 1000:.2f}", "s", "to build 21,005 lines"), (f"{builds[large][1]:.0f}", "ms", "to judge those 21,005 lines again before they run")))

def outcomes():
    """{language: {flaw: what happened}}. The one that stopped the most comes first, which is Doom with all of them."""
    results, language = {}, None
    for line in read("docs/compare/results-flaws.txt").splitlines():
        if line.startswith("=="): language = line.split()[1]; results[language] = {}
        elif line.strip() and not line.startswith(" "): results[language][line.split()[0]] = re.split(r",| \(", line[10:44].strip())[0].lower()
    stopped = lambda language: sum(r != "through" for r in results[language].values())
    return {language: results[language] for language in sorted(results, key=stopped, reverse=True)}

def board():
    """Each attack, and what came out of it in every language: the words of the stored run."""
    found, results, language = {}, outcomes(), None
    for line in read("docs/compare/results-flaws.txt").splitlines():
        if line.startswith("=="): language = line.split()[1]
        elif line.startswith("          ["): found[language, last] = line.strip()[1:-1]
        elif line.strip():
            last = line.split()[0]
            out, _, error = line[44:].partition(" | ")
            # Some results are longer than their column. What the program printed stands behind them.
            found[language, last] = (error if results[language][last] == "stopped" else out.partition(") ")[2] if line[43:44].strip() else out).strip()
    def words(language, flaw):
        """What the program printed, or what stopped it, in one line."""
        says = found.get((language, flaw), "").replace("\\n", "  ")
        if rule := re.match(r"t\.doom:\d+: error\[(\w+)\]: (.*?)(?:;|$)", says): return f"{rule[1]}: {rule[2]}"
        return re.sub(r" \(execution stopped.*| *\(most recent call last\):?", "", says)[:110]
    tabs, panels = "", ""
    for i, (flaw, title) in enumerate(FLAWS.items()):
        rows = "".join(f'<li data-glass="plate" data-part="{flaw}-{i_}"{" data-dark" if r[flaw] == "through" else ""} class="is-{"refused" if r[flaw] == "through" else "sealed"}"><b>{html.escape(l)}</b><i>{"got through" if r[flaw] == "through" else {"not possible": "cannot be written"}.get(r[flaw], r[flaw])}</i><code>{html.escape(words(l, flaw))}</code></li>' for i_, (l, r) in enumerate(results.items()))
        tabs += f'<button type="button" role="tab" id="attack-{flaw}" aria-controls="out-{flaw}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}>{html.escape(title)}</button>'
        panels += f'<div role="tabpanel" id="out-{flaw}" aria-labelledby="attack-{flaw}"{"" if i == 0 else " hidden"}><h3>{html.escape(title)}</h3><ul class="outcome">{rows}</ul></div>'
    return f'<div class="board"><div class="attacks" role="tablist" aria-orientation="vertical" aria-label="Twenty attacks">{tabs}</div><div class="results">{panels}</div></div>'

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
    return f'<table class="table matrix"><thead><tr><th scope="col">Mistake</th>{head}</tr></thead><tbody>{rows}</tbody><tfoot><tr><th scope="row">Got through</th>{total}</tr></tfoot></table>'

def home(shell, times):
    """The landing page."""
    site, version = shell.site, shell.version
    tries = [(title, source, compiled(source)) for title, source in attempts()]
    write("attempts.json", json.dumps([{"source": s, "answer": v} for _, s, v in tries]))
    tabs, panels = arsenal()
    page = signs(read("site/index.html"))
    title, about = "Doom: a secure programming language for people and AI agents", "A secure programming language that looks like Rust: SQL injection, leaked keys and broken access control do not compile. With accounts, live pages and AI tools."
    around = shell.around("", title, about, site, "website", seo.home(site, REPO, version, about), "style", "page", social="Doom: the programming language with built-in security")
    text = fill(page, site=site, repo=REPO, home=AUTHOR[1], author=AUTHOR[2], version=version.rpartition(".")[0], **around,
        attempts="".join(f'<button type="button" data-attempt="{i}" aria-pressed="{str(i == 0).lower()}">{html.escape(t[0])}</button>' for i, t in enumerate(tries)),
        painted=html.escape(tries[0][1]), first=html.escape(tries[0][1]), verdict=verdict(tries[0][2]), waffle=waffle(), codes=len(CODES), ahead=ahead(), apps=repository("doom-apps"),
        words=read("site/words.html"), lens=art.picture("audit"), forged=read("site/forged.html"), sigil=sigil(), stopped=stopped(), sampletabs=tabs, samples=panels, round=round_(), benefits=benefits(BENEFITS[:6]), fast=fast(), windows=windows(),
        guides="".join(f'<li><a href="docs/{n}"><b>{BY_NAME[n].short}</b><span>{BY_NAME[n].line}.</span>{icon("arrow")}</a></li>' for n in FIRST))
    write("index.html", text)
    return ("", "Start page", title, "site", about, re.sub(r'<table>.*?</table>|<textarea.*?</textarea>', " ", text[text.index("<main>"):text.index("</main>")], flags=re.S), None)
