"""The documentation part of the site: a page for each guide, the start page, the search and the files for machines."""
import html, json, re, subprocess, sys
import reference, search, seo
from common import RAW, REPO, command, fill, read, repository, slug, write
from guides import LONG, anchored, article, chapters, coded, guide, in_chapters, leads_to, minutes, numbered
from icons import icon
from pages import ARTICLES, BESIDE, BY_NAME, EDIT, GROUPS, HOMES, LISTED, MADE, RECIPES, START_ABOUT

def tries():
    """What the search offers before anybody has typed. It is in the page already, so that nothing moves when the script comes."""
    found = json.loads(re.search(r"const TRIES = (\[.*?\]);", read("site/search.js"))[1])
    return "".join(f'<button type="button" class="chip">{t}</button>' for t in found)

def aside(found):
    """What is on this page, beside the text. The parts of a chapter are shown while somebody reads it."""
    if len(found) < 3: return ""
    link = lambda t: f'<a href="#{t["id"]}">{t["name"]}</a>'
    below = lambda t: f'<ul>{"".join(f"<li>{link(c)}</li>" for c in t["children"])}</ul>' if t["children"] else ""
    items = "".join(f'<li{" class=part" if t.get("part") else ""}>{link(t)}{below(t)}</li>' for t in found)
    return f'<nav class="here" aria-label="On this page"><details class="fold"><summary>On this page</summary><ul>{items}</ul></details></nav>'

def menu(here, parts=()):
    """All pages by groups, with this one marked. A page to look something up in shows its `parts` below its name."""
    def one(p):
        own = f'<ul>{"".join(f"""<li><a href="#{id}">{name}</a></li>""" for id, name in parts)}</ul>' if p.name == here and parts else ""
        return f'<li data-words="{html.escape(p.line)}"><a href="{p.name}"{" aria-current=page" if p.name == here else ""}>{p.short}</a>{own}</li>'
    start = f'<a class="first" href="./"{" aria-current=page" if here == "index" else ""}>Overview</a>'
    return start + "".join(f'<details open data-id="{id}"><summary>{name}</summary><ul>{"".join(one(p) for p in pages if p in LISTED)}</ul></details>' for id, name, _, pages in GROUPS)

def correct(page):
    return f'<a class="edit" href="{REPO}/edit/main/{EDIT.get(page.name, page.source)}">{icon("pen")}Edit on GitHub</a>'

def ending(at):
    """Below the text: what goes with the page, where to correct it, and the pages before and after."""
    page = LISTED[at]
    more = "".join(f'<li><a href="{n}">{BY_NAME[n].short}</a></li>' for n in page.more if n in BY_NAME)
    more += "".join(f'<li><a href="{repository(n)}">{says}</a></li>' for n, says in BESIDE.get(page.name, ()) if repository(n))
    way = "".join(f'<a class="card {side}" href="{LISTED[to].name}"><span>{says}</span><b>{LISTED[to].short}</b></a>' for side, says, to in (("back", "Before this", at - 1), ("on", "Read on", at + 1)) if 0 <= to < len(LISTED))
    return (f'<aside class="after" aria-label="About this page"><div><p>Goes with this</p><ul>{more}</ul></div>{correct(page)}</aside>'
            f'<nav class="next" aria-label="Before and after this page">{way}</nav>')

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

def crumbs(*steps):
    """The way to this page. The last step is the page itself."""
    *before, last = steps
    return f'<nav class="crumbs" aria-label="Breadcrumb"><ol>{"".join(f"""<li><a href="{to}">{name}</a></li>""" for name, to in before)}<li aria-current="page">{last}</li></ol></nav>'

def documentation(site, version, shell):
    """Writes everything below docs/, and what machines read. Returns the minutes that each page takes, what the search has to know,
    and the day of the last change of each address."""
    done = subprocess.run([command(), "explain", "--json"], capture_output=True, encoding="utf-8")
    if done.returncode: sys.exit(done.stderr)
    known = recipes()
    sections = chapters(guide("SPEC.md")[1])
    indexed, days, times = [], [(site + "docs/", seo.changed("site/docs.html", "site/pages.py"))], {}
    around = lambda name, *rest: shell.around(f"docs/{name}", *rest, "docs", "guide", "../")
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
        # A single line is a command to copy, and is seen as a whole.
        body = re.sub(r'<pre tabindex="0"><code>(?=[^\n]*\n?</code>)', '<pre class="one" tabindex="0"><code>', body)
        # The page has its title already, so every other one is below it.
        body, times[page.name] = anchored(f'<h1 id="">.</h1>{body}').removeprefix('<h1 id="">.</h1>'), minutes(body)
        long = len(body) > LONG and page.name not in MADE
        group = next(g for g in GROUPS if page in g[3])
        way = crumbs(("Docs", "./"), (group[1], f"./#{group[0]}"), page.short)
        lead = fill(read("site/lead.html"), crumbs=way, title=title, byline=byline, minutes=times[page.name], pdf=ARTICLES[page.name]) if page.name in ARTICLES else ""
        head = "" if lead else f'<header class="title"><h1>{title}</h1><div class="frieze" data-runes="{html.escape(page.line)}" aria-hidden="true"></div></header>'
        # Some pages have another one outside of the documentation that says the same and is the one to find.
        address = f"{site}{HOMES.get(page.name, 'docs/' + page.name)}"
        day = seo.changed(page.source, *reference.SOURCES if page.name == "functions" else ())
        data = seo.article(site, address, page.title, page.about, day, [("Doom", site), ("Documentation", site + "docs/"), (page.short, address)])
        look = "guide" + (" article" if page.name in ARTICLES else " wide" if page.name in MADE else "") + (" long" if long else "") + ("" if len(heads) > 2 or page.name in MADE else " short")
        parts = [(id, re.sub("<[^>]+>", "", name)) for id, name in re.findall(r'<h2 id="([^"]+)">(.*?)</h2>', body)] if page.name in MADE else ()
        write(f"docs/{page.name}.html", fill(read("site/guide.html"), look=look, menu=menu(page.name, parts), icon=icon("menu"), crumbs=way, here=aside(heads), lead=lead, title=f'<div class="over">{"" if lead else way}{correct(page)}</div>{head}', text=f'<div class="prose">\n{in_chapters(body) if long else body}\n</div>', ending=ending(at),
                                             **around(page.name, page.title, page.about, address, "article", data)))
        kind = {"cookbook": "recipe", "spec": "spec", "functions": "function", "errors": "code"}.get(page.name, "guide")
        indexed.append((f"docs/{page.name}", page.short, page.title, kind, page.about, body, ready))
        if page.name not in HOMES: days.append((address, day))
    start(site, version, shell, known, times)
    models(site, version)
    return times, indexed, days

def start(site, version, shell, known, times):
    """The first page of the documentation: the search, the shortest ways in, and every page."""
    own = {r[0]: r for r in known}
    line = lambda p, id: f'<li data-item data-part="{id}"><a href="{p.name}"><b>{p.short}</b><span>{p.line}</span>{"" if p.name in (*MADE, "spec", "changelog") else f"<i>{times[p.name]} min</i>"}</a></li>'
    shelves = "".join(f'<section class="set" id="{id}" data-group aria-labelledby="{id}-title"><header><h2 id="{id}-title">{name}</h2><p>{says}</p></header><ul>{"".join(line(p, id) for p in pages if p in LISTED)}</ul></section>' for id, name, says, pages in GROUPS)
    made = ""
    for id, title, program, shows in (own[r] for r in RECIPES):
        shows = re.sub("`([^`]+)`", r"<code>\1</code>", html.escape(shows, quote=False))
        made += (f'<details name="recipe"><summary><b>{title}</b><span>{shows}</span></summary><div class="code"><pre tabindex="0"><code class="doom">{html.escape(program.rstrip(), quote=False)}</code></pre></div>'
                 f'<p><a href="cookbook#{id}">{title}: how it works</a></p></details>')
    data = seo.article(site, site + "docs/", "Documentation of Doom", START_ABOUT, None, [("Doom", site), ("Documentation", site + "docs/")])
    text = fill(read("site/docs.html"), icon=icon("search"), tries=tries(), version=version, repo=REPO, shelves=shelves, recipes=made, codes=len(reference.CODES), count=len(known), agent="agents", guides=f'<a href="{repository("doom-guides")}">Seven guides to build along</a>' if repository("doom-guides") else "",
                chips=reference.chips("part", "Show", [("", "Everything"), *((g[0], g[1]) for g in GROUPS)]))
    write("docs/index.html", fill(read("site/guide.html"), look="begin", menu=menu("index"), icon=icon("menu"), crumbs=crumbs("Docs"), here="", lead="", title="", text=text, ending="",
                                  **shell.around("docs/", "Doom documentation: guides, recipes and reference", START_ABOUT, site + "docs/", "website", data, "docs", "guide", "../")))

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
