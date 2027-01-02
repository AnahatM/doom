"""The map of what there is to know about Doom: points, and what leads from one to the other.

site/graph.json has it: {"nodes": [{"id", "title", "group", "url", "text"}], "links": [[from, to]]}. It comes from the repository
doom-knowledge. To refresh it, copy `graph.json` from there over the one here. Without that file the guides themselves are the map:
each page is a point, and each link in its text a line.
"""
import json, os, re, sys
from common import HERE, read
from guides import leads_to
from pages import BY_NAME, GROUPS, LISTED

def data(site):
    """The map, with addresses that hold on this site."""
    if os.path.exists(os.path.join(HERE, "graph.json")):
        found = checked(json.loads(read("site/graph.json")))
        for node in found["nodes"]: node["url"] = re.sub(r"^https://doom-lang\.com/", "", node.get("url") or "")
        return found
    nodes, links = [], set()
    for _, group, _, pages in GROUPS:
        for p in pages:
            if p not in LISTED: continue
            nodes.append({"id": p.name, "title": p.short, "group": group, "url": f"docs/{p.name}", "text": p.line})
            if not p.source.endswith(".md"): continue
            for target in re.findall(r"\]\(([^)\s]+)\)", read(p.source)):
                to = leads_to(p.source, target).partition("#")[0]
                if to in BY_NAME and to != p.name: links.add(tuple(sorted((p.name, to))))
    # The words of the language are points too, and lead to the pages that explain them.
    explained = {"judge": "security", "sealed": "security", "forged": "security", "doomed": "errors", "verdict": "errors", "Doomfile": "packages"}
    for word, means in re.findall(r"^\| \*\*(.+?)\*\* \| [^|]* \| (.+?) \| .+? \|$", read("docs/lexicon.md").partition("\n## ")[0], re.M):
        id = f"word-{word.lower()}"
        nodes.append({"id": id, "title": word, "group": "Words", "url": "docs/lexicon", "text": re.sub(r"[`*]", "", means)})
        links.add((id, "lexicon"))
        if word in explained: links.add((id, explained[word]))
    return checked({"nodes": nodes, "links": sorted(map(list, links))})

def checked(found):
    """Stops the build if a line leads to a point that is not there."""
    known = {n["id"] for n in found["nodes"]}
    if lost := {i for pair in found["links"] for i in pair} - known: sys.exit(f"site/graph.json has links to {', '.join(sorted(lost))}, and no such points")
    return found
