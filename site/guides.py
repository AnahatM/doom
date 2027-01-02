"""Markdown files as HTML for the site: links that work there, headings that can be linked to, tables and programs in frames."""
import html, os, posixpath, re
from common import REPO, ROOT, read, slug
from pages import LINKS

PROGRAM, KEEP = r"<pre>.*?</pre>", r"(<pre.*?</pre>|<code>.*?</code>|<a .*?</a>|<h\d.*?</h\d>)"

def leads_to(source, target):
    """Where a link in a guide leads: a page of the site by its name, a file under assets/ or pdf/, or an address at GitHub."""
    if re.match(r"[a-z]+:|#", target): return target
    path, _, part = target.partition("#")
    path = posixpath.normpath(posixpath.join(posixpath.dirname(source), path))
    if path.startswith(("docs/assets/", "docs/pdf/")): new = "../" + path.removeprefix("docs/")
    else: new = LINKS.get(path) or f"{REPO}/blob/main/{path}"
    return new + ("#" + part if part else "")

def linked(text, source, seen=lambda to: to):
    """The links and pictures of a text from Markdown lead to where they are on the site. Only real tags are changed: a program that
    shows `href="/orders"` shows exactly that. `seen` turns an address as the guides see it into one from elsewhere."""
    to = lambda m: f'{m[1]}="{html.escape(seen(leads_to(source, html.unescape(m[2]))))}"'
    return re.sub(r"<(?:a|img)\b[^>]*>", lambda tag: re.sub(r'\b(href|src)="([^"]+)"', to, tag[0]), text)

def guide(source):
    """A Markdown file as HTML, and its headings."""
    import markdown
    # On GitHub two spaces are enough to put a list into another one, so they are here too.
    made = markdown.Markdown(tab_length=2, extensions=["tables", "fenced_code", "sane_lists", "toc"], extension_configs={"toc": {"slugify": slug}})
    text = made.convert(read(source))
    text = linked(text, source)
    # A picture that says how large it is keeps that.
    text = re.sub(r'(<img (?![^>]* width=)[^>]*src="\.\./assets/([^"]+)")', lambda m: m[1] + sized(m[2]), text)
    count = iter(range(1, 1000))
    text = re.sub(r"<table>.*?</table>", lambda m: framed(m[0], count), text, flags=re.S)
    text = re.sub(PROGRAM, lambda m: '<div class="code"><pre tabindex="0">' + m[0][5:] + "</div>", text, flags=re.S)
    # The later parts of the specification stand beside its chapters.
    first, *parts = made.toc_tokens
    return text, first["children"] + [t for p in parts for t in ({**p, "children": [], "part": True}, *p["children"])]

def sized(name):
    """The width and height of a picture, so that the text does not jump when it arrives."""
    path = os.path.join(ROOT, "docs", "assets", name)
    if name.endswith(".png"):
        with open(path, "rb") as fh: head = fh.read(24)
        wide, high = int.from_bytes(head[16:20], "big"), int.from_bytes(head[20:24], "big")
    else:
        with open(path, encoding="utf-8") as fh: wide, high = re.search(r'viewBox="0 0 ([\d.]+) ([\d.]+)"', fh.read()).groups()
    return f' width="{round(float(wide))}" height="{round(float(high))}" loading="lazy" decoding="async"'

def framed(table, count):
    """Two columns fit on a phone. A wider table scrolls inside its frame, also with the keyboard."""
    columns = table.partition("</tr>")[0].count("<th")
    # A head without a word in it is a head of nothing.
    table = table.replace("<th></th>", "<td></td>")
    if columns < 3: return table
    if columns > 4: table = table.replace("<table>", '<table class="many">')
    return f'<div class="scroll" tabindex="0" role="region" aria-label="Table {next(count)}">{table}</div>'

def anchored(text):
    """Every heading below the title becomes a link to itself. A page has one title: later ones come below it."""
    seen = []
    def one(m):
        level, id, inside = int(m[1]), m[2], m[3]
        seen.append(level)
        if level == 1 and seen.count(1) == 1: return m[0]
        part = ' class="part"' if level == 1 else ""
        return f'<h{max(level, 2)}{part} id="{id}"><a class="anchor" href="#{id}">{inside}</a></h{max(level, 2)}>'
    return re.sub(r'<h([1-6]) id="([^"]*)">(.*?)</h\1>', one, text, flags=re.S)

# From this many characters on, a page is laid out chapter by chapter, as somebody comes near.
LONG = 60_000

def in_chapters(text):
    """Each chapter in a section of its own. docs.css guesses its height from how long it is, in five steps."""
    tall = lambda part: 1 + sum(len(re.sub("<[^>]+>", "", part)) > letters for letters in (1200, 2600, 5500, 11000))
    first, *rest = re.split(r"(?=<h2 )", text)
    return first + "".join(f'<section class="chapter tall-{tall(part)}">{part}</section>' for part in rest)

def chapters(found):
    """The chapters of a text by their numbers: {"5.6": "56-what-a-function-promises"}."""
    return {t["name"].split(" ")[0].rstrip("."): t["id"] for h in found for t in [h, *h["children"]] if t["name"][0].isdigit()}

def numbered(text, numbers, there, word):
    """`section 5.6` becomes a link, outside of code, links and headings. `there` is the page with the sections, or empty for
    this one, where (5.6) is a link too."""
    to = lambda n: f'<a href="{there}#{numbers[n[0]]}">{n[0]}</a>' if n[0] in numbers else n[0]
    number = r"\d+(?:\.\d+)?"
    parts = re.split(KEEP, text, flags=re.S)
    for i in range(0, len(parts), 2):
        parts[i] = re.sub(rf"\b{word}s? {number}(?:(?:, | and | to ){number})*", lambda m: re.sub(number, to, m[0]), parts[i])
        if not there: parts[i] = re.sub(r"(?<=\()\d+\.\d+(?=\))", to, parts[i])
    return "".join(parts)

def coded(text, codes):
    """An error code in a sentence leads to its explanation."""
    parts = re.split(KEEP, text, flags=re.S)
    parts[::2] = [re.sub(r"\b[BJR]\d{3}\b", lambda m: f'<a class="rule" href="errors#{m[0].lower()}">{m[0]}</a>' if m[0] in codes else m[0], p) for p in parts[::2]]
    return "".join(parts)

def article(source):
    """One of the long texts: its title, the line below it, the text and its headings. References such as [12] become links."""
    text, found = guide(source)
    title, byline, text = re.fullmatch(r"<h1[^>]*>(.*?)</h1>\n<p>(.*?)</p>\n(.*)", text, re.S).groups()
    body, _, listed = text.partition('<h2 id="references">')
    total = listed.count("<li>")
    cite = lambda m: "[" + re.sub(r"\d+", lambda n: f'<a href="#ref-{n[0]}">{n[0]}</a>' if 0 < int(n[0]) <= total else n[0], m[1]) + "]"
    parts = re.split(KEEP, body, flags=re.S)
    if total: parts[::2] = [re.sub(r"\[(\d+(?:, \d+)*)\]", cite, p) for p in parts[::2]]
    body = numbered("".join(parts), chapters(found), "", "Section")
    count = iter(range(1, total + 1))
    if listed: listed = '<h2 id="references">' + re.sub("<li>", lambda _: f'<li id="ref-{next(count)}">', listed)
    return title, byline, body + listed, found

def minutes(text):
    """How long a text takes to read, without its list of references."""
    text = text.partition(' id="references"')[0]
    return max(1, round(len(re.sub("<[^>]+>", " ", text).split()) / 220))
