"""What all scripts of the site share: where things are, and how files are read, filled in and written."""
import os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
# Where the site is built, and what serve.py shows. SITE_OUT names another folder, to try something out beside what others look at.
OUT = os.path.abspath(os.environ.get("SITE_OUT") or os.path.join(HERE, "out"))
# A build writes here, and takes the place of OUT only when it is whole. So whoever looks at the site never sees half of one.
MAKING = OUT + ".new"
REPO = "https://github.com/doom-lang/doom"
# Where Doom can be followed: icon, name of the service, name there, address.
CHANNELS = (
    ("github", "GitHub", "doom-lang", "https://github.com/doom-lang"),
    ("youtube", "YouTube", "@Doom-lang", "https://www.youtube.com/@Doom-lang"),
    ("x", "X", "@doom_lang", "https://x.com/doom_lang"),
    ("instagram", "Instagram", "@doom.lang", "https://www.instagram.com/doom.lang/"),
)
# Who makes Doom: the site, and the profile at GitHub.
AUTHOR = ("Anahat Mudgal", "https://anahatmudgal.com", "https://github.com/AnahatM")
# What lies at github.com/doom-lang: name, its stone (gems.py), one sentence, and whether anybody can open it. The bar, the foot and
# the pages take it from here. What is not public yet is on no page. Change False to True when it is.
REPOSITORIES = (
    ("doom", "scales", "The language: compiler, judge, machine, and these docs", True),
    ("doom-guides", "flag", "Seven guides, each a program that runs, with its tests", True),
    ("doom-apps", "web", "Five working apps, and a script that attacks them", True),
    ("doom-knowledge", "graph", "All there is to know about Doom, as an Obsidian vault for people and agents", True),
    ("setup-doom", "check", "A GitHub Action that checks your package on every push", True),
    ("doom-audit", "shield", "Sixteen checks for apps in other languages, as a skill for your agent and as a command", True),
)
RAW = REPO.replace("github.com", "raw.githubusercontent.com") + "/main"

def read(path):
    """A file of the repository, by its path from the root."""
    with open(os.path.join(ROOT, *path.split("/")), encoding="utf-8") as fh: return fh.read()

def alone(page):
    """Marks what holds one link and nothing else, so that the link can be as large as a thumb needs it."""
    return re.sub(r"<(li|td|p|dt|h3)>(?=<a (?:(?!</a>).)*</a>\.?</\1>)", r'<\1 class="alone">', page, flags=re.S)

def addressed(text):
    """The host hides what looks like a mail address, also in programs, and puts it back with a script. Whoever reads the page without
    that script would get a broken program, so each address says that it stays."""
    parts = re.split(r"(<!--.*?-->|<(?:script|style|title|textarea)\b.*?</(?:script|style|title|textarea)>|<[^<>]*>)", text, flags=re.S)
    return "".join(part if part.startswith("<") else re.sub(r"[\w.%+-]+@[\w-]+(?:\.[\w-]+)+", r"<!--email_off-->\g<0><!--/email_off-->", part) for part in parts)

def write(name, text):
    if name.endswith(".html"): text = addressed(alone(text))
    os.makedirs(os.path.dirname(os.path.join(MAKING, name)), exist_ok=True)
    with open(os.path.join(MAKING, name), "w", encoding="utf-8", newline="\n") as fh: fh.write(text)

def fill(template, **values):
    """Puts every value in its place, and stops if one is missing."""
    return re.sub(r"\{\{(\w+)\}\}", lambda m: str(values[m[1]]), template)

def command():
    """The compiler, which has to be built already."""
    doom = os.path.join(ROOT, "target", "release", "doom" + (".exe" if os.name == "nt" else ""))
    if not os.path.exists(doom): sys.exit("build Doom first: cargo build --release")
    return doom

def on_github():
    """[name, stone, sentence, address] of the repositories that are public."""
    return [(name, sign, says, f"https://github.com/doom-lang/{name}") for name, sign, says, public in REPOSITORIES if public]

def repository(name):
    """The address of a repository that is public, or nothing."""
    return next((address for n, _, _, address in on_github() if n == name), None)

def slug(text, _=None): return re.sub(r"[^\w -]", "", text).lower().replace(" ", "-")
