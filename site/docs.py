"""The documentation part of the site: a page for each guide, the start page, the search and the files for machines."""
import html, json, re, subprocess, sys
from typing import NamedTuple
import draw, reference, search, seo
from common import RAW, REPO, command, fill, read, slug, write
from guides import LONG, anchored, article, chapters, coded, guide, in_chapters, leads_to, minutes, numbered
from icons import icon
from pages import ARTICLES, BY_NAME, EDIT, GROUPS, LISTED, MADE, RECIPES, START_ABOUT

class Shell(NamedTuple):
    """What every page has around its text. `root` leads from a page to the start of the site."""
    site: str
    brand: str
    footer: str

    def around(self, name, title, about, address, kind, data, root="../"):
        """Without an address the page is one that nobody should find."""
        found = f'<link rel="canonical" href="{address}">\n<meta property="og:url" content="{address}">' if address else '<meta name="robots" content="noindex">'
        own = ("cookbook", "functions", "errors")
        mark = {to: ' aria-current="page"' if to == name else "" for to in ("index", *own)}
        # A page without a word of its own in the bar belongs to "Docs".
        if name and name not in mark: mark["index"] = ' aria-current="true"'
        return dict(head=fill(read("site/head.html"), title=html.escape(title), about=html.escape(about), found=found, kind=kind, data=data, site=self.site, root=root, lime=draw.LIME),
                    bar=fill(read("site/bar.html"), root=root, brand=self.brand, repo=REPO, search=icon("search"), **mark), footer=self.footer)

def tries():
    """What the search offers before anybody has typed. It is in the page already, so that nothing moves when the script comes."""
    found = json.loads(re.search(r"const TRIES = (\[.*?\]);", read("site/search.js"))[1])
    return "".join(f'<button type="button" class="chip">{t}</button>' for t in found)

def aside(found):
    """What is on this page. The parts of a chapter are shown while somebody reads it."""
    if len(found) < 3: return ""
    link = lambda t: f'<a href="#{t["id"]}">{t["name"]}</a>'
    below = lambda t: f'<ul>{"".join(f"<li>{link(c)}</li>" for c in t["children"])}</ul>' if t["children"] else ""
    items = "".join(f'<li{" class=part" if t.get("part") else ""}>{link(t)}{below(t)}</li>' for t in found)
    return f'<nav class="here" aria-label="On this page"><details class="fold"><summary>On this page</summary><ul>{items}</ul></details></nav>'

def menu(here):
    """All pages by groups, with this one marked."""
    one = lambda p: f'<li><a href="{p.name}"{" aria-current=page" if p.name == here else ""}>{p.short}</a></li>'
    return "".join(f'<p id="menu-{id}">{name}</p><ul aria-labelledby="menu-{id}">{"".join(one(p) for p in pages if p in LISTED)}</ul>' for id, name, _, pages in GROUPS)

def ending(at):
    """Below the text: what goes with the page, where to correct it, and the pages before and after."""
    page = LISTED[at]
    more = "".join(f'<li><a href="{n}">{BY_NAME[n].short}</a></li>' for n in page.more if n in BY_NAME)
    way = "".join(f'<a class="{side}" href="{LISTED[to].name}"><span>{says}</span><b>{LISTED[to].short}</b></a>' for side, says, to in (("back", "Before this", at - 1), ("on", "Read on", at + 1)) if 0 <= to < len(LISTED))
    return (f'<aside class="after" aria-label="About this page"><div><p>Goes with this</p><ul>{more}</ul></div><a class="edit" href="{REPO}/edit/main/{EDIT.get(page.name, page.source)}">{icon("pen")}Edit this page</a></aside>'
            f'<nav class="way" aria-label="Before and after this page">{way}</nav>')

def recipes():
    """[id, title, program, what it shows] of the cookbook."""
    text = read("docs/cookbook.md")
    shows = {id: what for id, what in re.findall(r"^\| \[.+?\]\(#([\w-]+)\) \| (.+?) \|$", text, re.M)}
    found = [(slug(title), title, program, shows.get(slug(title), "")) for title, program in re.findall(r"^## ([^\n]+)\n(?:(?!^## ).)*?^(?:```|~~~doom)\n(.*?)^(?:```|~~~)", text, re.M | re.S)]
    if gone := set(RECIPES) - {r[0] for r in found}: sys.exit(f"RECIPES in site/pages.py names {', '.join(sorted(gone))}, and the cookbook has no such recipe")
    return found

def answers():
    """The questions and answers as plain text, for the structured data of their page."""
    text, _ = guide("docs/questions.md")
    return [(search.plain(heading), search.plain(re.sub(r'<div class="code">.*?</div>', "", words, flags=re.S))) for _, heading, words in search.sections(text) if heading]

def documentation(site, version, shell):
    """Writes everything below docs/, the index of the search, and what machines read. Returns the minutes that each page takes."""
    done = subprocess.run([command(), "explain", "--json"], capture_output=True, encoding="utf-8")
    if done.returncode: sys.exit(done.stderr)
    known = recipes()
    sections = chapters(guide("SPEC.md")[1])
    indexed, days, times = [], [], {}
    for at, page in enumerate(LISTED):
        title, byline, heads, ready = page.short, "", [], None
        if page.name == "functions": body, ready = reference.functions_page(known)
        elif page.name == "errors": body, ready = reference.errors_page(json.loads(done.stdout))
        elif page.name in ARTICLES: title, byline, body, heads = article(page.source)
        else:
            body, heads = guide(page.source)
            title, body = re.match(r"\s*<h1[^>]*>(.*?)</h1>\s*(.*)", body, re.S).groups()
            body = numbered(body, sections, "" if page.name == "spec" else "spec", "[Ss]ection")
        if page.name not in MADE: body = coded(body, reference.CODES)
        # The page has its title already, so every other one is below it.
        body, times[page.name] = anchored(f'<h1 id="">.</h1>{body}').removeprefix('<h1 id="">.</h1>'), minutes(body)
        long = len(body) > LONG and page.name not in MADE
        group = next(g for g in GROUPS if page in g[3])
        crumbs = f'<nav class="crumbs" aria-label="Breadcrumb"><ol><li><a href="./">Docs</a></li><li><a href="./#{group[0]}">{group[1]}</a></li><li aria-current="page">{page.short}</li></ol></nav>'
        lead = fill(read("site/lead.html"), crumbs=crumbs, title=title, byline=byline, minutes=times[page.name], pdf=ARTICLES[page.name]) if page.name in ARTICLES else ""
        # The frieze below a title spells what the page is for.
        head = "" if lead else f'<header class="title">{crumbs}<h1>{title}</h1><div class="frieze" data-runes="{html.escape(page.line)}" aria-hidden="true"></div></header>'
        address = f"{site}docs/{page.name}"
        day = seo.changed(page.source, *reference.SOURCES if page.name == "functions" else ())
        data = seo.article(site, address, page.title, page.about, day, [("Doom", site), ("Documentation", site + "docs/"), (page.short, address)], answers() if page.name == "questions" else ())
        look = "guide" + (" article" if lead else " whole" if page.name in MADE else "") + (" long" if long else "") + ("" if len(heads) > 2 else " alone")
        write(f"docs/{page.name}.html", fill(read("site/guide.html"), look=look, lead=lead, menu=menu(page.name), here=aside(heads), title=head, text=in_chapters(body) if long else body, ending=ending(at),
                                             **shell.around(page.name, page.title, page.about, address, "article", data)))
        kind = {"cookbook": "recipe", "spec": "spec", "functions": "function", "errors": "code"}.get(page.name, "guide")
        indexed.append((page.name, page.short, page.title, kind, page.about, body, ready))
        days.append((address, day))
    start(site, version, shell, known, times)
    names, texts = search.index(indexed)
    write("search/names.json", names)
    write("search/texts.json", texts)
    write("sitemap.xml", seo.sitemap([(site, seo.changed("site/index.html")), (site + "docs/", seo.changed("site/docs.html", "site/pages.py")), *days]))
    write("robots.txt", seo.robots(site))
    root = seo.path(site)
    write("404.html", fill(read("site/404.html"), root=root, icon=icon("search"), tries=tries(), **shell.around("", "No such page | Doom", "This page does not exist. Search the documentation of Doom, or go to its start.", None, "website", "", root)))
    models(site, version)
    return times

def start(site, version, shell, known, times):
    """The first page of the documentation."""
    own = {r[0]: r for r in known}
    line = lambda p: f'<li><a href="{p.name}"><b>{p.short}</b><span>{p.line}</span>{"" if p.name in (*MADE, "spec", "changelog") else f"<i>{times[p.name]} min</i>"}</a></li>'
    shelves = "".join(f'<section class="set" id="{id}" aria-labelledby="{id}-title"><header><h2 id="{id}-title">{name}</h2><p>{says}</p></header><ul>{"".join(line(p) for p in pages if p in LISTED)}</ul></section>' for id, name, says, pages in GROUPS)
    made = ""
    for i, (id, title, program, shows) in enumerate(own[r] for r in RECIPES):
        shows = re.sub("`([^`]+)`", r"<code>\1</code>", html.escape(shows, quote=False))
        made += (f'<details name="recipe"{" open" if i == 0 else ""}><summary><b>{title}</b><span>{shows}</span></summary><div class="code"><pre tabindex="0"><code class="doom">{html.escape(program.rstrip(), quote=False)}</code></pre></div>'
                 f'<p><a href="cookbook#{id}">{title}: how it works</a></p></details>')
    agent = BY_NAME.get("agents") or BY_NAME["tools"]
    data = seo.article(site, site + "docs/", "Documentation of Doom", START_ABOUT, None, [("Doom", site), ("Documentation", site + "docs/")])
    write("docs/index.html", fill(read("site/docs.html"), icon=icon("search"), tries=tries(), arrow=icon("arrow"), version=version, repo=REPO, shelves=shelves, recipes=made, codes=len(reference.CODES), count=len(known), agent=agent.name, agentshort=agent.short,
                                  guideminutes=times["beginners-guide"], paperminutes=times["paper"], **shell.around("index", "Doom documentation: guides, recipes and reference", START_ABOUT, site + "docs/", "website", data)))

def models(site, version):
    """llms.txt with a line for each page, and llms-full.txt with all guides in one text."""
    listed = "\n\n".join(f"## {name}\n\n" + "\n".join(f"- [{p.short}]({site}docs/{p.name}): {p.line}" for p in pages if p in LISTED) for _, name, _, pages in GROUPS)
    write("llms.txt", fill(read("site/llms.txt"), pages=listed, site=site, repo=REPO))
    left_out = ("spec", "paper", "contributing", "changelog", "functions")
    text = lambda name, source: seo.standing_alone(read(source).strip(), f"{site}docs/{name}", lambda to: leads_to(source, to))
    skill = re.sub(r"^---\n.*?\n---\n", "", text("", "skills/doom/SKILL.md"), flags=re.S).strip()
    parts = [f"# Doom {version}: all guides in one text\n\nFrom {site}docs/. Not in here: the specification ({RAW}/SPEC.md) and the paper ({RAW}/docs/paper.md).", skill]
    parts += [f"<!-- {site}docs/{p.name} -->\n\n{text(p.name, p.source)}" for p in LISTED if p.name not in left_out]
    known = reference.functions([])[0]
    one = lambda f: f'- `{f["form"]}`{" Needs `" + f["needs"] + "`." if f["needs"] else ""} {f["what"]}{"" if f["apart"] else " " + f["labels"]}'
    parts.append(f"<!-- {site}docs/functions -->\n\n## Built-in functions\n\n" + "\n".join(map(one, known)) + f"\n\nFor functions on texts and lists: {next(f for f in known if f['apart'])['labels']}")
    write("llms-full.txt", "\n\n".join(parts) + "\n")
