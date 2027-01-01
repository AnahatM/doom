"""What all scripts of the site share: where things are, and how files are read, filled in and written."""
import os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OUT = os.path.join(HERE, "out")
REPO = "https://github.com/doom-lang/doom"
RAW = REPO.replace("github.com", "raw.githubusercontent.com") + "/main"

def read(path):
    """A file of the repository, by its path from the root."""
    with open(os.path.join(ROOT, *path.split("/")), encoding="utf-8") as fh: return fh.read()

def write(name, text):
    os.makedirs(os.path.dirname(os.path.join(OUT, name)), exist_ok=True)
    with open(os.path.join(OUT, name), "w", encoding="utf-8", newline="\n") as fh: fh.write(text)

def fill(template, **values):
    """Puts every value in its place, and stops if one is missing."""
    return re.sub(r"\{\{(\w+)\}\}", lambda m: str(values[m[1]]), template)

def command():
    """The compiler, which has to be built already."""
    doom = os.path.join(ROOT, "target", "release", "doom" + (".exe" if os.name == "nt" else ""))
    if not os.path.exists(doom): sys.exit("build Doom first: cargo build --release")
    return doom

def slug(text, _=None): return re.sub(r"[^\w -]", "", text).lower().replace(" ", "-")
