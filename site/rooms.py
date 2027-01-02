"""Every page outside of the documentation. pages.py lists them in ROOMS, and the text of each is in site/rooms. What can be counted,
run or read from the repository is filled in here, so that no page says something that the repository does not."""
import checks, html, json, os, posixpath, re, shutil, sys, tempfile
import art, examples, graph, guides, landing, pictures, press, scenes, search, seo, tools
from common import CHANNELS, HERE, REPO, ROOT, fill, on_github, read, repository, write
from features import FEATURES
from icons import icon
from pages import ARTICLES, BY_NAME, GROUPS, LISTED, ROOMS, called
from gems import stone
from shell import CUT, sign_of as stone_of, signs

e = lambda text: html.escape(text, quote=False)

def prose(text, source):
    """A piece of a guide as HTML, with links that hold at the root of the site. `source` is the file that it comes from."""
    import markdown
    made = markdown.markdown(text, tab_length=2, extensions=["tables", "fenced_code", "sane_lists"])
    def leads(m):
        to = guides.leads_to(source, html.unescape(m[1]))
        return f'href="{html.escape(to if re.match(r"[a-z]+:", to) else posixpath.normpath(posixpath.join("docs", to)))}"'
    return re.sub(r'href="([^"]+)"', leads, made)

def line(text, source): return re.sub(r"^<p>|</p>$", "", prose(re.sub(r"\s+", " ", text.strip()), source))

def part(source, heading, level="##"):
    """The text below a heading of a guide, up to the next one of its kind."""
    found = re.search(rf"^{level} {re.escape(heading)}\n(.*?)(?=^#{{1,{len(level)}}} |\Z)", read(source), re.M | re.S)
    if not found: sys.exit(f"{source} has no heading `{heading}` any more. Correct site/rooms.py")
    return found[1].strip()

def points(text):
    """The points of a Markdown list."""
    return [p.strip() for p in re.findall(r"^- (.+?)(?=^- |\n\n|\Z)", text + "\n", re.M | re.S)]

def rows(table):
    """The rows of a Markdown table, without its head."""
    return [[cell.strip() for cell in re.split(r"(?<!\\)\|", row.strip().strip("|"))] for row in table.splitlines() if row.startswith("|")][2:]

def pairs(items):
    """Names with their meaning, as a list."""
    return "".join(f"<div><dt>{name}</dt><dd>{says}</dd></div>" for name, says in items)

# The stone of each group of features.
GROUPED = {"safe": "shield", "web": "web", "data": "stack", "language": "star", "work": "terminal"}

def twins():
    """One live page in two windows. mosaic.js lets somebody pin a note."""
    notes = "<ul><li>Buy more Assam</li><li>Chai for Friday</li></ul>"
    window = lambda who: f'<div class="twin"><b>{who}</b><form><input name="text" aria-label="Note of {who}" placeholder="Your note" autocomplete="off" maxlength="60"><button class="button small scripted">Pin it</button></form>{notes}</div>'
    return f'<div class="twins">{window("Ann")}{window("Bob")}</div>'

def contract():
    """The same promise twice: once it does not hold, and once it is proved. Both answers are real."""
    short = read("site/explained/size.doom")
    line = "    if asked > 100 { return 100 }"
    if line not in short: sys.exit("site/explained/size.doom changed. Correct rooms.contract")
    tabs, panels = "", ""
    for i, (name, kind, source) in enumerate((("Without a lower limit", "repaired", short), ("With one line more", "sealed", short.replace(line, "    if asked < 1 { return 1 }\n" + line)))):
        with tempfile.TemporaryDirectory() as folder:
            with open(os.path.join(folder, "size.doom"), "w", encoding="utf-8", newline="\n") as fh: fh.write(source)
            says = examples.doom(folder, "prove", "size.doom").rpartition("\n")[0]
        tabs += f'<button type="button" role="tab" id="bound-{i}" aria-controls="bounds-{i}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}>{name}</button>'
        panels += f'<div class="pane-of is-{kind}" role="tabpanel" id="bounds-{i}" aria-labelledby="bound-{i}"{"" if i == 0 else " hidden"}>{pictures.bounds(i == 1)}<pre tabindex="0"><code class="doom">{e(re.search(r"^fn size.*?^}", source, re.M | re.S)[0])}</code></pre><samp>{e(re.sub(r" {2,}", "  ", says))}</samp></div>'
    return f'<div class="promise"><div class="tabs" role="tablist" aria-label="Two versions of a function">{tabs}</div>{panels}</div>'

def features(shell, times):
    """Each feature with its picture and its line of code, and that line has to stand in a guide or in a program of the site."""
    sources = [*(f"docs/{n}" for n in os.listdir(os.path.join(ROOT, "docs")) if n.endswith(".md")), *(f"site/samples/{n}" for n in os.listdir(os.path.join(HERE, "samples"))), "site/trace/shop.doom"]
    known, made, demos = "".join(map(read, sources)), "", {"live": twins, "contract": contract}
    for name, id, about, some in FEATURES:
        items, first = "", "" if name == FEATURES[0][0] else " hidden data-findable"
        for title, says, code, more, look in some:
            if code not in known: sys.exit(f"site/features.py shows `{code}`, and no guide has this line any more")
            picture, wide, *shape = look.split()
            shows = demos[picture]() if picture in demos else scenes.DRAWN[picture]()
            tile = (f'<li class="tile glass w{wide} {" ".join(shape)}" data-plays><div class="shows">{shows}</div><div class="tells"><h3><a href="{more}">{title}</a></h3><p>{says}</p>'
                      f'<pre><code class="{"sh" if code.startswith("doom ") else "doom"}">{e(code)}</code></pre></div></li>')
            items += tile
        made += f'<section class="group" role="tabpanel" id="{id}" aria-labelledby="to-{id}"{first}><header class="section-head"><h2>{name}</h2><p>{about}</p></header><ul class="mosaic">{items}</ul></section>'
    tabs, panels = landing.samples()
    return dict(sampletabs=tabs, samples=panels, jumps="".join(f'<button type="button" role="tab" id="to-{id}" aria-controls="{id}" aria-selected="{str(not i).lower()}"{" tabindex=-1" if i else ""}>{stone(GROUPED[id])}{name}</button>' for i, (name, id, *_) in enumerate(FEATURES)), groups=made, proof=landing.proof(), review=landing.review())

def all_cases(): return re.search(r"All ([\d,]+) cases pass", read("docs/paper.md"))[1]

def attacked():
    """Hours and number of the random attacks, from the stored measurement."""
    fuzz = json.loads(read("docs/measured.json"))["fuzz"]
    kinds = [fuzz[k] for k in ("artifacts", "sources", "reference", "secrets")]
    return sum(k[0] for k in kinds), sum(k[1] for k in kinds)

def how(shell, times):
    """One program on its way, as the commands print it."""
    with tempfile.TemporaryDirectory() as folder:
        shutil.copy(os.path.join(HERE, "trace", "shop.doom"), folder)
        source, place = read("site/trace/shop.doom").rstrip(), os.path.join(folder, "shop.doomed")
        def put(text):
            with open(place, "w", encoding="utf-8", newline="\n") as fh: fh.write(text)
        built = examples.doom(folder, "build", "shop.doom")
        inspected = examples.doom(folder, "inspect", "shop.doomed").splitlines()
        judged = examples.doom(folder, "judge", "shop.doomed")
        with open(place, encoding="utf-8") as fh: sealed = fh.read()
        put(sealed.replace("SELECT name", "SELECT names", 1))
        broken = examples.doom(folder, "judge", "shop.doomed", fails=True)
        put(sealed)
        ran = examples.doom(folder, "run", "shop.doomed", "--input", "name=tea", "--trace").splitlines()
    at = next(i for i, l in enumerate(inspected) if '"SELECT' in l)
    code = "\n".join(l[4:] for l in inspected[at:at + 5])
    trace = "\n".join(re.sub(r" {3,}", "  ", l) for l in ran if "db.query(" in l or "input(" in l or "print(" in l)
    typed = lambda command, answer: f'<code class="typed wraps">{e(command)}</code><samp>{e(answer)}</samp>'
    stages = [
        ("code", "", "You write", "Ordinary code. The value stands inside the SQL, as in any careless program.", f'<code class="doom">{e(source)}</code>'),
        ("stamp", "compiler", "The compiler asks where every value comes from", "<code>name</code> comes from outside, so it is bound as a value and never becomes a part of the statement. What has no right answer would be refused here.", typed("$ doom build shop.doom", built)),
        ("medal", "compiler", "It seals the bytecode", "The statement now has a <code>?</code> where the value was. The file also holds the permissions and the verdict, with a seal over all of it.", typed("$ doom inspect shop.doomed", code)),
        ("scales", "judge", "The judge trusts nobody", "Also not the compiler. It reads the bytecode again and compares the seal. One letter more is enough to fail.", typed("$ doom judge shop.doomed", judged) + typed("# the same file with one letter more\n$ doom judge shop.doomed", broken)),
        ("chip", "runtime", "The machine asks before every effect", "Each value carries its label. Before the database, a page, a file or a server sees anything, the machine looks at the labels again.", typed("$ doom run shop.doomed --input name=tea --trace", trace)),
    ]
    hours, tried = attacked()
    weakened = re.search(r"It weakened ([\d,]+) checks, one at a time, and ([\d,]+) of them made a test fail", read("docs/paper.md"))
    used = (("serde, toml", "JSON and the Doomfile"), ("rusqlite", "SQLite, which is part of the command"), ("rustls, ring", "HTTPS"), ("argon2", "Passwords"), ("ed25519-dalek, sha2, hmac", "Signatures, seals and webhooks"), ("cap-std", "Files that cannot lead out of their folder"), ("regex, clap, getrandom", "Patterns, the command line, random values"))
    made = (("1", "specification, before the code", "Every rule has a place in it, and the code follows the text. <a href=\"docs/spec\">Read it</a>"), ("2", "implementations", "Once in Python as a reference, once in Rust. Programs built by one run on the other."), (all_cases(), "cases that say what has to happen", "Most of them are attacks, and none knows which implementation it tests."),
            (f"{hours:.0f}", "processor hours of random attacks", f"{tried / 1e6:.0f} million changed programs, and none that the judge accepted broke a rule."), (weakened[1], "checks taken away, one at a time", f"A test noticed {weakened[2]} of them. None of the others was a hole. <a href=\"docs/paper\">The paper has all of it</a>"))
    gates = "".join(f'<li class="is-{kind}" data-gate="{kind}"><i data-glass="station" data-part="{kind}" data-sign="{sign}"></i><b>{name}</b><span>{asks}</span></li>' for kind, sign, name, asks in (("compiler", "stamp", "Compiler", "Where is it from?"), ("judge", "scales", "Judge", "Was it changed?"), ("runtime", "chip", "Machine", "May it do this?")))
    return dict(forged=read("site/forged.html"), gates=gates, stages="".join(f'<li data-by="{by}"{f" class=is-{by}" if by else ""}>{stone(sign)}<div class="says"><h2>{title}</h2><p>{says}</p></div><figure class="code"><pre tabindex="0">{shows}</pre></figure></li>' for sign, by, title, says, shows in stages),
                parts=pairs(used), made="".join(f"<li><b>{n}</b><div><h3>{what}</h3><p>{says}</p></div></li>" for n, what, says in made))

# Habits that agents bring from other languages: the words that find the row in docs/agents.md, and where somebody learns them.
HABITS = [("`price: Float`", "rust python typescript"), ("name.trim()", "rust typescript"), ("A query by id", "rust python typescript"), ('"{len(xs)}"', "python typescript"), ("`null`", "rust typescript"), ("`cron`", "python typescript"),
          ('secret("TOKEN")', "rust python typescript"), ("xs.map(f)", "rust typescript"), ("INTEGER PRIMARY KEY", "rust python typescript"), ("_ =>", "rust typescript"), ("encodeURIComponent", "python typescript"), ('row["name"]', "python typescript")]
# What a tool does, its stone, the colour of its result, and whether it writes.
TOOLS = {"check": ("finds", "stop", "refused"), "fix": ("repairs", "pen", "repaired"), "format": ("tidies", "lines", "repaired"), "test": ("tries", "flask", "sealed"), "prove": ("proves", "tick", "sealed"), "explain": ("explains", "ask", "untrusted"), "guide": ("reads up", "book", "untrusted"), "review": ("reports", "scales", "judge")}
SAYS = {"check": "Everything that is wrong, with its reason and its fix.", "fix": "Repairs what has one right answer, and says what is left.", "format": "Gives files the usual layout.", "test": "Runs the tests. Nothing outside is touched.", "prove": "Says which contracts are sure to hold, and which value breaks one.",
        "explain": "One rule: why it is there, and the program that is right.", "guide": "Searches the guides of the version that is installed.", "review": "What became wider since yesterday. This is for a person."}
ORDER = ("check", "fix", "format", "guide", "test", "explain", "review", "prove")

def orbit(source):
    """The tools around the agent, each with a real call and a real answer."""
    named = [r[0].strip("`") for r in rows(part(source, "The tools of `doom mcp`"))]
    if sorted(named) != sorted(TOOLS): sys.exit(f"{source} names other tools than site/rooms.py: {', '.join(set(named) ^ set(TOOLS))}")
    answers, tabs, panels = tools.answers(), "", ""
    for i, name in enumerate(ORDER):
        does, sign, kind = TOOLS[name]
        writes = name in ("fix", "format")
        call, answer = answers[name]
        look = "" if answer[0] in "{[" else ' class="wraps"'
        tabs += f'<button type="button" role="tab" data-glass="block" data-part="{name}" data-sign="{sign}" data-above id="tool-{name}" data-tool="{name}" aria-controls="call-{name}" aria-selected="{str(i == 0).lower()}"{"" if i == 0 else " tabindex=-1"}><code>{name}</code><span>{does}</span>{"<em>writes</em>" if writes else ""}</button>'
        panels += (f'<div class="call is-{kind}" role="tabpanel" id="call-{name}" aria-labelledby="tool-{name}"{"" if i == 0 else " hidden"}><p>{SAYS[name]}</p><figure class="code"><figcaption>The agent calls</figcaption><pre tabindex="0"><code class="data wraps">{e(call)}</code></pre></figure>'
                   f'<figure class="code answer"><figcaption>Doom answers</figcaption><pre tabindex="0"><code class="{"data wraps" if not look else "wraps"}">{e(answer)}</code></pre></figure></div>')
    hub = '<div class="centre" aria-hidden="true" data-glass="station" data-part="agent" data-sign="agent"></div>'
    return f'<div class="orbit"><div class="ring"><div class="seats" role="tablist" aria-label="Eight tools">{tabs}</div>{hub}</div><div class="calls">{panels}</div></div>'

def turning(source):
    """A habit on one side, and what Doom has for it on the other."""
    table, cards = rows(part(source, "What models get wrong")), ""
    for words, known in HABITS:
        row = next((r for r in table if words in r[0]), None)
        if not row: sys.exit(f"{source} has no habit with `{words}` any more. Correct HABITS in site/rooms.py")
        cards += f'<li data-known="{known}"><button type="button" class="turns" aria-pressed="false"><span class="front is-refused"><small>The habit</small><span>{line(row[0], source)}</span></span><span class="back is-sealed"><small>In Doom</small><span>{line(row[1], source)}</span></span></button></li>'
    chips = "".join(f'<button type="button" data-known="{id}" aria-pressed="{str(not id).lower()}">{name}</button>' for id, name in (("", "All"), ("rust", "Rust"), ("python", "Python"), ("typescript", "TypeScript")))
    return f'<div class="choice-row scripted"><div class="tabs" role="group" aria-label="Habits from">{chips}</div><button type="button" class="button deep small" data-turn-all aria-pressed="false">Turn all</button></div><ul class="deck">{cards}</ul>'

def trip():
    """One real round, step by step, with where the program is (loop.js)."""
    made = examples.loop()
    source, last, (first, second) = made["first"].splitlines(), made["last"].splitlines(), made["found"]
    cut = lambda text: e(text.strip())
    where = next(l for l in made["review"].splitlines() if "/orders/" in l).strip()
    steps = [("ask", "", "", "You ask", "A page for a product, and one for an order.", ""),
             ("write", "", "", "The agent writes", "Both pages work, and each has a flaw.", f'<code class="doom">{cut(source[first["line"] - 1])}</code>'),
             ("refuse", "refused", "2", "Doom refuses both", "One answer, with the line, the reason and the fix of each.", f'<samp>line {first["line"]}  {first["code"]}  {e(first["message"].split(";")[0])}\nline {second["line"]}  {second["code"]}  {e(second["message"].split(";")[0].split(",")[0])}</samp>'),
             ("write", "repaired", "1", "One is repaired", "It has one right answer, so <code>fix</code> writes it.", f'<code class="doom">{cut(first["edits"][0]["new"])}</code>'),
             ("write", "repaired", "0", "One is a decision", "Whose orders are these? The agent has to say it.", f'<code class="doom">{cut(last[second["line"] - 1])}</code>'),
             ("seal", "sealed", "ok", "You read the review", "Nothing to refuse is left. You see who may open what.", f'<samp>{cut(where)}</samp>')]
    if (first["code"], second["code"]) != ("B020", "B035"): sys.exit("site/loop/shop.doom has other flaws now. Correct rooms.trip")
    items = "".join(f'<li><button type="button" data-way="{way}" data-kind="{kind}" data-left="{left}" aria-current="{"step" if i == 0 else "false"}"><b>{name}</b><span>{says}</span></button>{f"<pre{f" class=is-{kind}" if kind else ""}>{code}</pre>" if code else ""}</li>' for i, (way, kind, left, name, says, code) in enumerate(steps))
    place = lambda name, label, sign: scenes.part(name, label, sign)
    drawing = f'<div class="trip" aria-hidden="true">{place("agent", "Agent", "agent")}{place("doom", "Doom", "doom")}{place("you", "You", "people")}<b class="left-over"></b></div>'
    return f'<div class="trip-of calm"><div class="stage">{drawing}<button type="button" class="button deep small scripted" data-again>Play again</button></div><ol class="legs">{items}</ol></div>'

def asks(source):
    """What an agent writes when it needs more than it may have, as the guide shows it."""
    words = re.sub(r"(?m)^> ?", "", re.search(r"(?:^> .*\n)+", part(source, "Ask for a permission"), re.M)[0])
    return prose(words, source)

def agents(shell, times):
    source = "docs/agents.md"
    setup = part(source, "Set up")
    mcp, words = re.search(r"~~~json\n(\{.*?\n\})\n~~~", setup, re.S)[1], re.search(r"~~~\n(This project.*?)\n~~~", setup, re.S)[1]
    vault = repository("doom-knowledge")
    count = lambda path: len(read(path).split())
    reads = [("docs/short", "page", "On one page", f"{count('docs/short.md'):,} words. The same as <code>doom guide --short</code>."), ("llms.txt", "link", "llms.txt", "The list of all pages, for models."), ("llms-full.txt", "book", "All guides in one text", "For a model with room for it.")]
    if vault: reads.append((vault, "graph", "All of Doom as notes", "A repository to clone beside your project."))
    return dict(repo=REPO, mcp=e(tools.laid(json.loads(mcp), most=44)), shell=e(words), trip=trip(), orbit=orbit(source), turning=turning(source), asks=asks(source), review=landing.review(),
                words=f"{count('docs/short.md'):,}", reads="".join(f'<li><a class="card glass" href="{to}">{stone(sign)}<b>{name}</b><span>{says}</span></a></li>' for to, sign, name, says in reads),
                limits="".join(f"<li>{line(p, source)}</li>" for p in points(part(source, "What this does not do"))[:3]))

def security(shell, times):
    signs_of = dict(zip((f"G{i}" for i in range(1, 9)), ("chip", "code", "world", "key", "lock", "rings", "scales", "clock")))
    names = dict(zip(signs_of, ("Memory stays whole", "Data never becomes code", "Text arrives as text", "Secrets stay secret", "Nothing beyond the list", "You choose the servers", "Only what was judged runs", "Nothing runs forever")))
    def one(id, says, by):
        # What the grammar does not allow is stopped before the compiler even begins.
        parts = [("compiler", "Grammar" if "grammar" in by else "Compiler", "compiler" in by or "grammar" in by), ("judge", "Judge", "judge" in by), ("runtime", "Machine", "runtime" in by)]
        lit = "".join(f'<span class="is-{kind}{"" if on else " off"}">{name}{"" if on else "<span class=hide> does not</span>"}</span>' for kind, name, on in parts)
        return f'<li class="glass" id="{id.lower()}" data-by="{" ".join(kind for kind, _, on in parts if on)}"><i data-glass="station" data-part="{id.lower()}" data-sign="{signs_of[id]}"></i><h3>{names[id]}</h3><p>{line(says, "docs/security.md")}</p><div class="by-whom">{lit}</div><b>{id}</b></li>'
    limits = [("Your rules", "Whether a program does what you meant. Doom knows known flaws, and not your business."), ("An audit", "Nobody outside the project has audited Doom. It is a research prototype and not for production."),
              ("A second pair of eyes", "You still need a review and a test. They have less to look for."), ("HTTPS for your server", "Put a proxy in front of it. Files for Caddy and nginx are in the repository."),
              ("Passkeys", "Accounts have passwords and a second factor, and no passkeys."), ("True answers from models", "An answer of an AI model never becomes code and never gets a permission. Whether it is true, Doom cannot tell."),
              ("An end for a key", "A signing key cannot expire. You can only stop trusting it."), ("Every system", "Doom is tested on Windows and Linux. macOS was tested with an earlier version.")]
    tried = attacked()[1]
    steps = ((all_cases(), "cases", "have to pass. Most of them are attacks."), (f"{tried / 1e6:.0f} million", "changed programs", "were thrown at it. Not one broke a guarantee."), (re.search(r"(\d+) attacks on the examples", read("docs/security.md"))[1], "attacks", "on the five examples. All of them were stopped."))
    who = "".join(f'<button type="button" class="is-{kind}" data-guard="{kind}" aria-pressed="{str(not kind).lower()}">{name}</button>' for kind, name in (("", "All eight"), ("compiler", "Compiler"), ("judge", "Judge"), ("runtime", "Machine")))
    return dict(repo=REPO, who=who, guarantees="".join(one(*r) for r in rows(part("docs/security.md", "Guarantees"))), limits="".join(f"<li><b>{a}</b><span>{b}</span></li>" for a, b in limits), numbers="".join(f"<li><b>{n}</b><div><h3>{what}</h3><p>{says}</p></div></li>" for n, what, says in steps),
                stopped=landing.stopped(), board=landing.board(), matrix=landing.matrix())

def lexicon(shell, times):
    source = "docs/lexicon.md"
    return dict(words=read("site/words.html"), benefits=landing.benefits(landing.BENEFITS), more_words=pairs((line(a, source), line(b, source)) for a, b in rows(part(source, "A few more"))), files=pairs((line(a, source), line(b, source)) for a, b in rows(part(source, "Files and messages"))))

def speed(shell, times):
    found = landing.measured()
    without, with_ = zip(*(found["labels"][t] for t in ("fib", "collatz", "page", "data")))
    more = sum(with_) / sum(without) - 1
    # The sentence of docs/performance.md, and only as long as the numbers say the same.
    if abs(more) > 0.02: sys.exit("docs/measured.json: the labels cost more than can be called nothing. Correct rooms.speed and docs/performance.md")
    most = max(sum(with_), sum(without))
    pair = "".join(f'<li{" class=own" if own else ""}><span>{name}</span>{landing.bar(t / most)}<b>{t:.0f} ms</b></li>' for name, t, own in (("With labels", sum(with_), True), ("Without", sum(without), False)))
    return dict(ahead=landing.ahead(), track=landing.track(), timed=landing.timed(), races=landing.races(), numbers=landing.building(), pair=f'<ul class="race lanes">{pair}</ul>', page=f'{found["web"]["one"]["Doom /people/city7"]:.2f}', many=f'{found["web"]["many"]["Doom"][2]:,.0f}')

def squares(count, of):
    """So many of so many, as squares to count."""
    across = 10
    return f'<svg class="tally" viewBox="0 0 {across * 12 - 2} {-(-of // across) * 12 - 2}" aria-hidden="true">' + "".join(f'<rect x="{i % across * 12}" y="{i // across * 12}" width="10" height="10"{' class="hit"' if i < count else ""}/>' for i in range(of)) + "</svg>"

def why(shell, times):
    return {f"minutes{i}": times[n] for i, n in enumerate(ARTICLES)} | {f"about{i}": html.escape(BY_NAME[n].line) + "." for i, n in enumerate(ARTICLES)} | dict(gap=pictures.gap(), forty=squares(40, 100), half=squares(50, 100), most=squares(76, 80), walls=pictures.walls())

# A picture for each part of a release.
SCENES = {"Security": "owner", "The language": "enum", "Pages and servers": "ui", "Data": "table", "APIs, agents and models": "agent", "Tools": "repair", "Running a program for others": "health"}

def new(shell, times):
    source, version, made = "CHANGELOG.md", shell.version, ""
    for name, body in re.findall(r"^### (.+?)\n(.*?)(?=^### |\Z)", part(source, version), re.M | re.S):
        # What breaks and what was wrong is for the whole list, to which this page leads.
        if name in ("What may need a change in your program", "Fixed"): continue
        if name not in SCENES: sys.exit(f"{source} has a new part `{name}`. Give it a picture in SCENES in site/rooms.py")
        every = [f"<li>{line(p, source)}</li>" for p in points(body)]
        # One left over is shown with the others.
        first = 3 if len(every) > 4 else len(every)
        rest = f'<details class="opens"><summary>{len(every) - first} more</summary><ul class="dots">{"".join(every[first:])}</ul></details>' if every[first:] else ""
        made += f'<li><div class="framed glass" data-plays>{scenes.DRAWN[SCENES[name]]()}</div><div><h2>{e(name)}</h2><ul class="dots">{"".join(every[:first])}</ul>{rest}</div></li>'
    when = next((p["date"] for p in published() if p["title"] == f"Doom {version}"), None)
    if not when: sys.exit(f"site/posts.json has no release `Doom {version}`. Add it with its day, once it is public")
    before = [(v, part(source, v).partition("\n\n")[0]) for v in re.findall(r"^## (\d\S*)$", read(source), re.M) if v != version]
    return dict(repo=REPO, version=version, day=day(when), sections=made, before=pairs((f'<a href="docs/changelog#{guides.slug(v)}">Doom {v}</a>', line(says, source)) for v, says in before))

def roadmap(shell, times):
    some = lambda heading: [line(p, "ROADMAP.md") for p in points(part("ROADMAP.md", heading))]
    releases = sorted((p for p in published() if p["kind"] == "release"), key=lambda p: p["date"])
    ideas = some("Ideas")
    stone_of_road = lambda i, sign, look="": f'<i data-glass="station" data-part="r{i}" data-sign="{sign}"{look}></i>'
    road = "".join(f'<li>{stone_of_road(i, "tick")}<b>{e(p["title"])}</b><span>{day(p["date"])}</span><p>{e(p["about"])}</p></li>' for i, p in enumerate(releases))
    road += "".join(f'<li class="idea">{stone_of_road(len(releases) + i, "", " data-dark")}<b>Idea</b><span>no date</span><p>{text}</p></li>' for i, text in enumerate(ideas))
    ways = " ".join(f"r{i}>r{i + 1}" for i in range(len(releases) + len(ideas) - 1))
    return dict(repo=REPO, ways=html.escape(ways), road=road, never="".join(f'<li class="glass is-refused">{stone("stop")}<p>{text}</p></li>' for text in some("Not planned")))

def asked():
    """[id, question, answer as HTML] of the questions and answers."""
    return [(guides.slug(q), q, prose(a.strip(), "docs/questions.md")) for q, a in re.findall(r"^## (.+?)\n(.*?)(?=^## |\Z)", read("docs/questions.md"), re.M | re.S)]

# The questions in groups. Each question of docs/questions.md belongs to one.
ASKED = (("What it is", "star", ("secure programming language", "information flow", "different from Rust")), ("Security", "shield", ("SQL injection", "scanner", "production")), ("Using it", "terminal", ("AI agents", "without installing")))

def questions(shell, times):
    dressed = lambda text: re.sub(r"<pre><code>(.*?)</code></pre>", r'<div class="code"><pre tabindex="0"><code class="doom">\1</code></pre></div>', text, flags=re.S)
    left, made = asked(), ""
    for name, sign, words in ASKED:
        some = [q for q in left if any(w in q[1] for w in words)]
        left = [q for q in left if q not in some]
        made += f'<section class="ask-group"><header>{stone(sign)}<h2>{name}</h2></header><div>' + "".join(f'<details class="opens" id="{id}"><summary><h3>{e(q)}</h3></summary><div>{dressed(a)}</div></details>' for id, q, a in some) + "</div></section>"
    if left: sys.exit(f"{left[0][1]}: this question has no group. Add it to ASKED in site/rooms.py")
    return dict(questions=made)

def places(): return "".join(f'<li><a href="{address}" rel="me">{stone(CUT[sign])}<b>{service}</b><span>{name}</span></a></li>' for sign, service, name, address in CHANNELS)

def community(shell, times):
    return dict(repo=REPO, site=shell.site, channels=places(), repositories="".join(f'<li><a class="card" href="{to}">{stone(sign)}<b>{name}</b><span>{e(says)}</span></a></li>' for name, sign, says, to in on_github()))

MONTHS = "January February March April May June July August September October November December".split()
def day(date):
    year, month, number = map(int, date.split("-"))
    return f"{MONTHS[month - 1]} {number}, {year}"

def published():
    """What is public, newest first. Only something that anybody can open belongs into site/posts.json."""
    return sorted(json.loads(read("site/posts.json")), key=lambda p: p["date"], reverse=True)

KINDS = {"film": ("film", "Film"), "post": ("page", "Post"), "paper": ("book", "Paper"), "release": ("seal", "Release")}
def posts(shell, times):
    made, all_ = "", published()
    for p in all_:
        sign, kind = KINDS[p["kind"]]
        links = "".join(f'<a href="{html.escape(to)}">{e(name)}</a>' for name, to in p["links"].items())
        made += f'<li class="glass {p["kind"]}"><img src="{p["picture"]}" alt="" decoding="async"><div><p class="when">{icon(sign)}{kind}<time datetime="{p["date"]}">{day(p["date"])}</time></p><h2>{e(p["title"])}</h2><p>{e(p["about"])}</p><p class="link-row">{links}</p></div></li>'
    films = any(p["kind"] == "film" for p in all_)
    return dict(posts=made, channels=places(), title="More of it" if films else "Films", says="New films and posts appear on these channels first." if films else "No film is public yet. They appear on these channels first, and then here.")

def checks_of_apps(shell, times):
    """doom-audit: how to run it, and its sixteen checks (checks.py)."""
    audit = repository("doom-audit")
    said = lambda text: re.sub(r"`` ?(.+?) ?``|`([^`]+)`", lambda m: f"<code>{m[1] or m[2]}</code>", re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", e(re.sub(r"\s+", " ", text))))
    def blocks(text):
        for block in re.split(r"\n\n(?=\S)", text):
            some = re.findall(r"^- (.+?)(?=\n- |\Z)", block, re.S | re.M)
            yield f'<ul class="dots">{"".join(f"<li>{said(p)}</li>" for p in some)}</ul>' if some else f"<p>{said(block)}</p>"
    ways = (("skill", "With your agent", "Copy the skills to where your agent looks for them, then ask for the check. It needs no key of its own.", f"git clone --depth 1 {audit}\ncp -r doom-audit/skills/* WHERE-YOUR-AGENT-LOOKS/"),
            ("alone", "Without a model", "The command checks secrets, settings and libraries, and points at places for the rest. At most three of the sixteen checks count as run, and the report says so.", f"cargo install --locked --git {audit} doom-audit     # builds the command with Rust\ndoom-audit                                           # checks this folder"),
            ("model", "With your own model", "A model that runs on your computer, or your own key and a budget that holds. We have never tried a paid service with it, so begin with a small budget.", "doom-audit --local NAME                     # a model that Ollama runs here\ndoom-audit --model NAME --estimate          # what a run could cost. It sends nothing\ndoom-audit --model NAME --budget 5"),
            ("mcp", "With an MCP server", "Any agent that speaks the Model Context Protocol gets the checks, your files with their secrets blanked, and a report that takes no finding without its quote.", "claude mcp add doom-audit -- doom-audit mcp"))
    tabs = "".join(f'<button type="button" role="tab" id="by-{k}" aria-controls="way-{k}" aria-selected="{str(not i).lower()}"{" tabindex=-1" if i else ""}>{name}</button>' for i, (k, name, *_) in enumerate(ways))
    panels = "".join(f'<div role="tabpanel" id="way-{k}" aria-labelledby="by-{k}"{" hidden" if i else ""}><p>{says}</p><div class="code"><pre tabindex="0"><code class="sh" id="run-{k}">{e(code)}</code></pre><button type="button" class="button deep small copy" data-copy="run-{k}">Copy</button></div></div>' for i, (k, name, says, code) in enumerate(ways))
    names = made = ""
    for i, c in enumerate(checks.known()):
        sign, name = checks.NAMES[c["id"]]
        names += f'<button type="button" role="tab" id="to-{c["id"]}" aria-controls="{c["id"]}" aria-selected="{str(not i).lower()}"{" tabindex=-1" if i else ""}>{stone(sign)}{name}</button>'
        pair = "".join(f'<figure class="code {kind}"><figcaption>{label}</figcaption><pre tabindex="0"><code>{e(c[key])}</code></pre></figure>' for kind, label, key in (("is-refused", "The flaw", "wrong"), ("is-trusted", "Repaired", "right")))
        made += (f'<article role="tabpanel" id="{c["id"]}" aria-labelledby="to-{c["id"]}"{" hidden data-findable" if i else ""}><h3>{e(c["title"])}</h3><div class="says">{"".join(blocks(c["what"]))}</div><div class="pair-of">{pair}</div>'
                 f'<div class="both"><div><h4>What makes a finding wrong</h4><ul class="dots">{"".join(f"<li>{said(p)}</li>" for p in c["refute"])}</ul></div><div><h4>In Doom</h4><ul class="dots">{"".join(f"<li>{said(p)}</li>" for p in c["doom"])}</ul></div></div>'
                 f'<p class="link-row"><a href="{audit}/blob/main/checks/{c["id"]}.md">The whole check</a>{"".join(f"<span>CWE-{n}</span>" for n in c["cwe"])}</p></article>')
    promises = (("book", "It reads", "It installs, builds and starts nothing of your app. Its reports go into a folder of their own."), ("key", "It blanks secrets", "Keys and passwords are blanked before anything is sent, shown or stored. One in an unknown form can get through."),
                ("shield", "Nothing comes to us", "No account, no upload, no counting of use. With a model, your code goes to the service that you chose."), ("page", "It says what is missing", "What was not checked is a part of the report of its own."))
    return dict(audit=audit, waytabs=tabs, ways=panels, names=names, checks=made, steps=scenes.audit(), promises="".join(f'<li class="card glass">{stone(sign)}<b>{name}</b><span>{says}</span></li>' for sign, name, says in promises))

def group_name(group): return "APIs" if group == "apis" else group[:1].upper() + group[1:]

def knowledge(shell, times):
    """The map for graph.js, and the same in words."""
    data = graph.data(shell.site)
    write("graph.json", json.dumps(data, ensure_ascii=False, separators=(",", ":")))
    by_id, near = {n["id"]: n for n in data["nodes"]}, {n["id"]: [] for n in data["nodes"]}
    for a, b in data["links"]: near[a].append(b); near[b].append(a)
    groups, made = list(dict.fromkeys(n["group"] for n in data["nodes"])), ""
    def one(n):
        name = f'<a href="{html.escape(n["url"])}">{e(n["title"])}</a>' if n.get("url") else e(n["title"])
        # The ones with the fewest ways lead to the closest thing. All of them are in the map.
        beside = sorted(dict.fromkeys(near[n["id"]]), key=lambda o: len(near[o]))[:6]
        return f'<li><b>{name}</b><span>{e(n.get("text", ""))}</span>{f"<small>Goes with {", ".join(e(by_id[o]["title"]) for o in beside)}</small>" if beside else ""}</li>'
    for g in groups:
        some = [n for n in data["nodes"] if n["group"] == g]
        made += f'<details class="opens"><summary>{e(group_name(g))} <i>{len(some)}</i></summary><ul class="entries">{"".join(map(one, some))}</ul></details>'
    vault = repository("doom-knowledge")
    large = max(groups, key=lambda g: sum(n["group"] == g for n in data["nodes"]))
    crowd = sum(n["group"] == large for n in data["nodes"])
    # More than a quarter of all points in one group would hide the others.
    aside = f'<label class="switch-line"><input type="checkbox" data-aside value="{html.escape(large)}"> Show all {crowd} {e(large)}</label>' if crowd > len(data["nodes"]) / 4 else ""
    return dict(aside=aside, legend="".join(f'<li><button type="button" class="chip" data-group="{html.escape(g)}" aria-pressed="false"><i></i>{e(group_name(g))}</button></li>' for g in groups), list=made, count=len(data["nodes"]), ways=f'{len(data["links"]):,}',
                vault=f'<p><a href="{vault}">The same as an Obsidian vault, for people and agents</a></p>' if vault else "")

def site_map(shell, times):
    row = lambda to, name, says: f'<li><a href="{to}">{e(name)}</a><span>{e(says)}</span></li>'
    block = lambda name, items: f'<section><h2>{name}</h2><ul>{"".join(row(*i) for i in items)}</ul></section>'
    made = block("Doom", [("./", "Start page", "Try to break it in your browser"), *((r.name, r.short, r.line) for r in ROOMS if r.name != "site-map")])
    made += "".join(block(f"Docs: {name}", [(f"docs/{p.name}", p.short, p.line) for p in pages if p in LISTED]) for _, name, _, pages in GROUPS)
    made += block("For machines", [("llms.txt", "llms.txt", "The pages, for models"), ("llms-full.txt", "llms-full.txt", "All guides in one text"), ("sitemap.xml", "sitemap.xml", "The addresses, for search engines"), ("graph.json", "graph.json", "The map of the knowledge"),
                                   ("install.sh", "install.sh", "The installer for macOS and Linux"), ("install.ps1", "install.ps1", "The installer for Windows"), ("doom-brand.zip", "doom-brand.zip", "Logos, colours and texts")])
    return dict(map=made + block("Elsewhere", [*((a, s, n) for _, s, n, a in CHANNELS), *((to, name, says) for name, _, says, to in on_github())]))

MAKERS = {"features": features, "how-it-works": how, "agents": agents, "audit": checks_of_apps, "security": security, "lexicon": lexicon, "speed": speed, "why-now": why, "new": new, "roadmap": roadmap, "questions": questions, "community": community, "posts": posts, "press": press.page, "knowledge": knowledge, "site-map": site_map}
# Files that a page is made from, beside its own text. They decide which day a search engine is told.
SOURCES = {"features": ("site/features.py",), "new": ("CHANGELOG.md",), "roadmap": ("ROADMAP.md",), "questions": ("docs/questions.md",), "agents": ("docs/agents.md",), "audit": ("site/checks.json",), "security": ("docs/security.md",), "posts": ("site/posts.json",), "press": ("site/press.py",), "knowledge": ("site/graph.json",), "lexicon": ("docs/lexicon.md",), "speed": ("docs/measured.json",)}

def onward(room):
    """Where to go on from here."""
    return "".join(f'<li><a class="card" href="{place}">{stone(stone_of(place))}<b>{html.escape(called(place)[0])}</b><span>{html.escape(called(place)[1])}</span>{icon("arrow")}</a></li>' for place in room.more)

def build(shell, times):
    """Writes the pages. Returns what the search has to know about each, and the day of its last change."""
    indexed, days = [], []
    for room in ROOMS:
        source = f"site/rooms/{room.name}.html"
        text = fill(signs(read(source)), masthead=art.head(room.name), **(MAKERS[room.name](shell, times) if room.name in MAKERS else {}))
        address = shell.site + room.name
        extra = [seo.asked(address, [(q, search.plain(re.sub(r"<pre.*?</pre>", "", a, flags=re.S))) for _, q, a in asked()])] if room.name == "questions" else []
        write(f"{room.name}.html", fill(read("site/room.html"), look=f"at-{room.name}", text=text, more=onward(room), **shell.around(room.name, room.title, room.about, address, "website", seo.room(shell.site, address, room, *extra), "rooms", "room")))
        words = "" if room.name in ("site-map", "knowledge") else re.sub(r"<(pre|figure|table)\b.*?</\1>", " ", text, flags=re.S)
        indexed.append((room.name, room.short, room.title, "site", room.about, words, None))
        days.append((address, seo.changed(source, *SOURCES.get(room.name, ()))))
    return indexed, days
