"""The index for site/search.js, made from the finished pages.

names.json has what decides most searches: pages, headings, functions, codes and recipes. texts.json has the words below them,
in the same order. The page loads both when somebody opens the search, the small one first.
"""
import html, json, re

# In the order of the filter in search.js.
KINDS = ["guide", "function", "code", "recipe", "spec", "site"]

def plain(markup):
    """The words of a piece of a page, without its markup."""
    markup = re.sub(r"</(?:p|li|td|th|h\d|pre|tr|figcaption)>|<br>", " ", markup)
    return re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", "", markup))).strip()

def sections(text):
    """[id, heading, words] for each heading of a page, and first what stands above them all."""
    parts = re.split(r'<h[2-4][^>]* id="([^"]+)"[^>]*>(.*?)</h[2-4]>', text, flags=re.S)
    return [("", "", parts[0]), *zip(parts[1::3], parts[2::3], parts[3::3])]

def index(pages):
    """pages: [address, title, long title, kind, about, text, ready], where `ready` is a list of [name, id, text, also, title] that a page
    gives instead of its headings."""
    names, texts, listed = [], [], []
    for at, (page, title, long, kind, about, text, ready) in enumerate(pages):
        listed.append([page, title])
        first = True
        if ready is not None:
            names.append([KINDS.index("guide"), title, at, "", long]); texts.append(about)
            for name, id, words, also, *more in ready:
                names.append([KINDS.index(kind), name, at, id, " ".join([also, *more]).strip()]); texts.append(re.sub(r"\s+", " ", words))
            continue
        for id, heading, words in sections(text):
            # Programs would drown the words of a guide. In a recipe the program is what people look for.
            if kind != "recipe": words = re.sub(r"<pre.*?</pre>", " ", words, flags=re.S)
            names.append([KINDS.index("guide" if first and kind == "recipe" else kind), title if first else plain(heading), at, id, long if first else ""])
            texts.append((about + " " if first else "") + plain(words))
            first = False
    small = lambda value: json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    return small({"pages": listed, "names": names}), small(texts)
