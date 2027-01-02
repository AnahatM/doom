"""What every page has around its text: the head, the bar and the foot."""
import html, os, re
from typing import NamedTuple
import draw
from common import AUTHOR, CHANNELS, HERE, REPO, fill, on_github, read
from gems import stone
from icons import icon
from pages import COLUMNS, ICONS, BY_ROOM, MENUS, called

PICTURED = "Insecure code is doomed. Doom, the programming language with built-in security"
BRAND = f'<svg viewBox="0 0 476 100" width="476" height="100" aria-hidden="true">{draw.mark(0, 0, 100, "currentColor", "currentColor", "var(--facet)", "var(--shade)")}{draw.word(118, 100, 70, "var(--ink)")}</svg>'
# The name as large as the page is wide. wordmark.js lights it, and reads the letters from here.
WORD = f'<svg viewBox="0 0 358 100">{draw.word(0, 100, 70, "currentColor")}</svg>'

# The stones of the channels.
CUT = {"github": "fork", "youtube": "play", "x": "x", "instagram": "camera"}

def sign_of(place): return BY_ROOM[place].icon if place in BY_ROOM else ICONS[place]

def channels(look, draw=icon):
    """A link to each place where Doom can be followed. `draw` makes its sign: a line, or a stone."""
    return [look.format(address=address, icon=draw(CUT[sign] if draw is stone else sign), service=service, name=name) for sign, service, name, address in CHANNELS]

def signs(text):
    """Puts the icons in their places: {{icon:name}} is a line, {{gem:name}} a stone."""
    return re.sub(r"\{\{(icon|gem):(\w+)\}\}", lambda m: (icon if m[1] == "icon" else stone)(m[2]), text)

class Shell(NamedTuple):
    site: str
    version: str

    def heads(self, root, here):
        """The bar: a button with a panel of links, or one link."""
        def link(place):
            short, line = called(place)
            return (f'<li><a href="{root}{place}"{" aria-current=page" if place == here else ""}>{stone(sign_of(place))}<b>{html.escape(short)}</b><span>{html.escape(line)}</span></a></li>')
        made = ""
        for id, name, parts in MENUS:
            if isinstance(parts, str):
                made += f'<li class="head"><a class="lid" href="{root}{parts}"{" aria-current=page" if parts == here else ""}>{name}</a></li>'
                continue
            inside = [place for _, places in parts if not isinstance(places, str) for place in places]
            mine = id == "docs" if here.startswith("docs/") else here in inside
            columns = ""
            for title, places in parts:
                if places == "channels": rows = "".join(channels('<li><a href="{address}" rel="me">{icon}<b>{service}</b><span>{name}</span></a></li>', stone))
                elif places == "repositories": rows = "".join(f'<li><a href="{to}">{stone(sign)}<b>{name}</b><span>{says}</span></a></li>' for name, sign, says, to in on_github())
                else: rows = "".join(map(link, places))
                columns += f'<div><p>{title}</p><ul>{rows}</ul></div>'
            made += (f'<li class="head"><button type="button" class="lid" aria-expanded="false" aria-controls="drop-{id}"{" data-here" if mine else ""}>{name}{icon("down")}</button>'
                     f'<div class="drop" id="drop-{id}">{columns}</div></li>')
        return made

    def columns(self, root, here):
        """The foot: the same pages again, by name only."""
        made = ""
        for title, places in COLUMNS:
            if places == "channels": rows = "".join(channels('<li><a href="{address}" rel="me">{icon}{service}</a></li>', stone))
            elif places == "repositories": rows = "".join(f'<li><a href="{to}">{name}</a></li>' for name, _, _, to in on_github())
            else: rows = "".join(f'<li><a href="{root}{p}"{" aria-current=page" if p == here else ""}>{html.escape(called(p)[0])}</a></li>' for p in places)
            made += f'<div><p>{title}</p><ul>{rows}</ul></div>'
        return made

    def around(self, here, title, about, address, kind, data, style, script, root="", social=None):
        """`here` is the address of the page from the root of the site. Without an `address` it is a page that nobody should find."""
        found = f'<link rel="canonical" href="{address}">\n<meta property="og:url" content="{address}">' if address else '<meta name="robots" content="noindex">'
        # A page can have a picture of its own for links to it.
        own = f'og/{here.strip("/").replace("/", "-") or "home"}.jpg'
        picture, pictured = (own, title) if os.path.exists(os.path.join(HERE, own)) else ("assets/social-preview.jpg", PICTURED)
        head = fill(read("site/head.html"), title=html.escape(title), social=html.escape(social or title), about=html.escape(about), found=found, kind=kind, data=data, site=self.site, root=root, picture=picture, pictured=html.escape(pictured), style=style, script=script)
        bar = fill(read("site/bar.html"), root=root or "./", brand=BRAND, repo=REPO, heads=self.heads(root, here), hub=icon("github"), search=icon("search"), sun=icon("sun", " sun"), moon=icon("moon", " moon"), menu=icon("menu", " open"), close=icon("close", " close"),
                   social="".join(channels('<a href="{address}" rel="me" aria-label="{service}">{icon}</a>')))
        footer = fill(read("site/footer.html"), repo=REPO, home=AUTHOR[1], author=AUTHOR[2], hub=icon("github"), columns=self.columns(root, here), version=self.version.rpartition(".")[0], word=WORD)
        return dict(head=head, bar=bar, footer=footer)
