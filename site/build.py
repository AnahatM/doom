#!/usr/bin/env python3
"""Builds the web site into site/out.

    cargo build --release
    pip install markdown
    python3 site/build.py [--wasm doom.wasm] [--address https://...]
    python3 site/serve.py

Colours, logo and charts come from docs/assets/draw.py, the guides from docs/, the table of flaws from the
stored results, and what the compiler says about each program from the compiler. Without --wasm the page shows
those answers and cannot check a changed program. site/publish.py does all of these steps.

landing.py makes the landing page, docs.py the documentation and rooms.py every other page. pages.py lists them all, and shell.py
has the bar and the foot around each of them. This file puts them together and looks for links that lead nowhere.
"""
import argparse, ast, collections, hashlib, html, os, posixpath, re, shutil, subprocess, sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(os.path.dirname(HERE), "docs", "assets")]
import art, draw, rooms, search, seo, style_check
from common import MAKING, OUT, ROOT, fill, read, write
from docs import documentation, tries
from icons import icon
from landing import home
from pages import BY_NAME, LINKS
from shell import Shell

# The installers of the repository, at a short address of the site. They are copied and never written again.
INSTALLERS = ("install.sh", "install.ps1")

# Style files: what every page has, and what one kind of page adds. tokens.css has every value, and the others only use them.
SHARED = ("tokens", "base", "button", "code", "tabs", "section", "lists", "bar", "foot", "search")
STYLES = {"style": ("live", "glass", "home"), "docs": ("docs",), "rooms": ("live", "glass", "shapes", "stage", "rooms")}

def tight(css):
    """The style without its remarks and its line breaks, which only the source needs."""
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    return re.sub(r"\s*([{}])\s*|;\s+", lambda m: m[1] or ";", css).replace(";}", "}")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--wasm", help="the compiler for the browser, from site/compiler")
    ap.add_argument("--address", default="https://doom-lang.com/", help="where the site will be")
    a = ap.parse_args()
    guides = {f"docs/{n}" for n in os.listdir(os.path.join(ROOT, "docs")) if n.endswith(".md")}
    if left := guides - LINKS.keys(): sys.exit(f"{', '.join(sorted(left))}: not on the site yet. Add a Page to GROUPS in site/pages.py")
    shutil.rmtree(MAKING, ignore_errors=True)
    os.makedirs(MAKING)
    shutil.copytree(os.path.join(HERE, "fonts"), os.path.join(MAKING, "fonts"))
    shutil.copytree(os.path.join(ROOT, "docs", "assets"), os.path.join(MAKING, "assets"), ignore=shutil.ignore_patterns("*.py", "__pycache__"))
    shutil.copytree(os.path.join(HERE, "apps"), os.path.join(MAKING, "apps"))
    art.copy()
    shutil.copytree(os.path.join(ROOT, "docs", "pdf"), os.path.join(MAKING, "pdf"))
    if a.wasm: shutil.copy(a.wasm, os.path.join(MAKING, "doom.wasm"))
    # theme.js runs before the page is painted, frame.js on every page, and then one for each kind of page with what it loads.
    for plain in ("_headers", *(n for n in sorted(os.listdir(HERE)) if n.endswith(".js"))): shutil.copy(os.path.join(HERE, plain), MAKING)
    for name in INSTALLERS: shutil.copyfile(os.path.join(ROOT, name), os.path.join(MAKING, name))
    # The colours of the brand, which draw.py also draws the logo and the charts with.
    brand = {"night": draw.NIGHT, "moss": draw.MOSS, "hedge": draw.HEDGE, "leaf": draw.LEAF, "fern": draw.FERN, "lime": draw.LIME, "glare": draw.GLARE, "light": draw.TEXT, "quiet-green": draw.QUIET, "white": "#ffffff"}
    colours = ":root{" + "".join(f"--{name}:{value};" for name, value in brand.items()) + "}\n"
    # One request for each page, and only the rules that it uses.
    for name, own in STYLES.items(): write(f"{name}.css", tight(colours + "".join(read(f"site/css/{part}.css") for part in (*SHARED, *own))))
    shell = Shell(a.address, re.search(r'^version = "([^"]+)"', read("Cargo.toml"), re.M)[1])
    times, guides, days = documentation(a.address, shell.version, shell)
    landing = home(shell, times)
    others, more = rooms.build(shell, times)
    names, texts = search.index([*guides, landing, *others])
    write("search/names.json", names)
    write("search/texts.json", texts)
    write("sitemap.xml", seo.sitemap([(a.address, seo.changed("site/index.html", "site/landing.py")), *more, *days]))
    write("robots.txt", seo.robots(a.address))
    root = seo.path(a.address)
    write("404.html", fill(read("site/404.html"), masthead=art.head("404", root), root=root, icon=icon("search"), tries=tries(), **shell.around("", "No such page | Doom", "This page does not exist. Search the site of Doom, or go to its start.", None, "website", "", "rooms", "room", root)))
    if broken := [*style_check.check(), *check(), *installers(), *hidden_names(), *shown_programs()]: sys.exit("\n".join(broken))
    shutil.rmtree(OUT, ignore_errors=True)
    shutil.move(MAKING, OUT)
    print(f"{sum(n.endswith('.html') for _, _, names in os.walk(OUT) for n in names)} pages in {OUT}" + ("" if a.wasm else ", without the compiler"))

def installers():
    """The installer that the site serves has to be the one that the repository has, byte for byte. Git names a file by its bytes, so
    the names have to be the same. A copy without history has nothing to compare with."""
    wrong = []
    for name in INSTALLERS:
        served = open(os.path.join(MAKING, name), "rb").read()
        known = subprocess.run(["git", "-C", ROOT, "rev-parse", f"HEAD:{name}"], capture_output=True, encoding="utf-8")
        if known.returncode == 0 and known.stdout.strip() != hashlib.sha1(b"blob %d\0" % len(served) + served).hexdigest():
            wrong.append(f"{name} on the site would differ from the one in the repository. Commit it, or check its line endings")
    return wrong

def shown_programs():
    """Every piece of code in a guide that the page does not show exactly as it is written, and every link that was made inside of one."""
    import markdown
    wrong, code = [], lambda text: [html.unescape(re.sub(r"<[^>]*>", "", c)).rstrip("\n") for c in re.findall(r"<code\b[^>]*>(.*?)</code>", re.sub(r"<!--.*?-->", "", text), re.S)]
    for name, page in BY_NAME.items():
        if not page.source.endswith(".md") or not os.path.exists(path := os.path.join(MAKING, "docs", f"{name}.html")): continue
        with open(path, encoding="utf-8") as fh: shown = collections.Counter(code(fh.read()))
        written = collections.Counter(code(markdown.markdown(read(page.source), tab_length=2, extensions=["tables", "fenced_code", "sane_lists"])))
        wrong += [f"docs/{name}.html does not show `{c.strip()[:70]}` of {page.source} as it is written" for c in written - shown]
    for folder, _, names in os.walk(MAKING):
        for n in names:
            if n.endswith((".html", ".json", ".txt")):
                with open(os.path.join(folder, n), encoding="utf-8") as fh:
                    if "blob/main//" in fh.read(): wrong.append(f"{n}: an address inside of a program was changed into a link to GitHub")
    return wrong

def hidden_names():
    """A module that gives a name twice, such as a function that is called like one it imports: the second hides the first."""
    wrong = []
    for n in sorted(os.listdir(HERE)):
        if not n.endswith(".py"): continue
        known = {}
        for node in ast.parse(read(f"site/{n}")).body:
            named = [a.asname or a.name.split(".")[0] for a in node.names] if isinstance(node, (ast.Import, ast.ImportFrom)) else [node.name] if isinstance(node, (ast.FunctionDef, ast.ClassDef)) else [t.id for t in node.targets if isinstance(t, ast.Name)] if isinstance(node, ast.Assign) else []
            for name in named:
                if name in known: wrong.append(f"site/{n}:{node.lineno}: `{name}` hides the one of line {known[name]}")
                known[name] = node.lineno
    return wrong

def check():
    """Every link inside the site that leads nowhere or takes a detour, and every page without exactly one title."""
    pages, broken = {}, []
    for folder, _, names in os.walk(MAKING):
        for n in names:
            path = os.path.join(folder, n)
            pages[os.path.relpath(path, MAKING).replace(os.sep, "/")] = open(path, encoding="utf-8").read() if n.endswith(".html") else ""
    broken += style_check.pages(pages)
    ids = {page: set(re.findall(r'\bid="([^"]+)"', text)) for page, text in pages.items()}
    for page, text in pages.items():
        if text and text.count("<h1") != 1: broken.append(f"{page} has {text.count('<h1')} titles and not one")
        # A name that lost all but its first letter. C is a language and X a channel.
        words = re.sub(r"<(svg|pre|code)\b.*?</\1>", "", text, flags=re.S)
        for kind, inside in ((kind, inside) for kind in ("h1", "h2", "h3", "a", "b", "summary") for inside in re.findall(rf"<{kind}\b[^>]*>(.*?)</{kind}>", words, re.S)):
            if re.fullmatch(r"[A-Za-z]", says := html.unescape(re.sub(r"<[^>]+>", "", inside)).strip()) and says not in "CX": broken.append(f"{page}: a <{kind}> says only `{says}`")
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
