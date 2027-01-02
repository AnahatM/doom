"""What search engines and models read: structured data, the map of the site, and the guides as one text."""
import json, re, subprocess
from urllib.parse import urljoin, urlsplit
from xml.sax.saxutils import escape
import common
from common import CHANNELS, ROOT

AUTHOR = {"@type": "Person", "name": common.AUTHOR[0], "url": common.AUTHOR[1], "sameAs": [common.AUTHOR[2]]}

def changed(*sources):
    """The day of the last change, or nothing where git does not know it: a copy without history, or work that is not saved yet."""
    def git(*words):
        done = subprocess.run(["git", "-C", ROOT, *words], capture_output=True, encoding="utf-8")
        return done.stdout.strip() if done.returncode == 0 else None
    if git("rev-parse", "--is-shallow-repository") != "false" or git("status", "--porcelain", "--", *sources) != "": return None
    return git("log", "-1", "--format=%cs", "--", *sources) or None

def script(data):
    # Data and no program, so the policy in _headers lets it stand. `<` could end the element.
    return '<script type="application/ld+json">' + json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c") + "</script>"

def trail(*steps):
    return {"@type": "BreadcrumbList", "itemListElement": [{"@type": "ListItem", "position": i + 1, "name": name, "item": address} for i, (name, address) in enumerate(steps)]}

def home(site, repo, version, about):
    return script({"@context": "https://schema.org", "@graph": [
        {"@type": "WebSite", "@id": site + "#site", "url": site, "name": "Doom", "description": about, "inLanguage": "en", "author": AUTHOR, "publisher": {"@id": site + "#doom"}},
        {"@type": "Organization", "@id": site + "#doom", "name": "Doom", "url": site, "logo": site + "assets/logo.svg", "founder": AUTHOR, "sameAs": [address for *_, address in CHANNELS]},
        {"@type": "SoftwareSourceCode", "name": "Doom", "description": about, "url": site, "codeRepository": repo, "version": version, "image": site + "assets/social-preview.jpg",
         "programmingLanguage": "Rust", "license": "https://www.apache.org/licenses/LICENSE-2.0", "author": AUTHOR, "about": {"@type": "ComputerLanguage", "name": "Doom", "url": site}}]})

def room(site, address, page, *extra):
    """A page outside of the documentation."""
    made = {"@type": "WebPage", "name": page.title, "description": page.about, "url": address, "inLanguage": "en", "author": AUTHOR, "isPartOf": {"@type": "WebSite", "@id": site + "#site", "name": "Doom", "url": site}}
    return script({"@context": "https://schema.org", "@graph": [made, trail(("Doom", site), (page.short, address)), *extra]})

def asked(address, questions):
    """Questions with their answers, for the one page that is made of them."""
    return {"@type": "FAQPage", "url": address, "mainEntity": [{"@type": "Question", "name": q, "acceptedAnswer": {"@type": "Answer", "text": a}} for q, a in questions]}

def article(site, address, title, about, day, steps):
    made = {"@type": "TechArticle", "headline": title, "description": about, "url": address, "mainEntityOfPage": address, "image": site + "assets/social-preview.jpg", "inLanguage": "en",
            "author": AUTHOR, "isPartOf": {"@type": "WebSite", "@id": site + "#site", "name": "Doom", "url": site}}
    if day: made["dateModified"] = day
    graph = [made, trail(*steps)]
    return script({"@context": "https://schema.org", "@graph": graph})

def sitemap(pages):
    """pages: [address, day or None]."""
    rows = "".join(f"  <url><loc>{escape(address)}</loc>{f'<lastmod>{day}</lastmod>' if day else ''}</url>\n" for address, day in pages)
    return f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n{rows}</urlset>\n'

def path(site): return urlsplit(site).path or "/"

def robots(site): return f"User-agent: *\nAllow: /\n\nSitemap: {site}sitemap.xml\n"

def standing_alone(markdown, base, leads):
    """A guide for a reader who has only this text: whole addresses, and headings one level further down, so that many guides fit
    under one title. Programs stay as they are. `leads` says where a link goes, seen from `base`."""
    def change(text):
        text = re.sub(r"(?<=\]\()([^)\s]+)(?=\))", lambda m: urljoin(base, leads(m[1])), text)
        return re.sub(r"^(#+ )", r"#\1", text, flags=re.M)
    parts = re.split(r"(^(?:```|~~~).*?^(?:```|~~~)[^\n]*$|`[^`\n]+`)", markdown, flags=re.S | re.M)
    parts[::2] = map(change, parts[::2])
    return "".join(parts)
