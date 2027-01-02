"""The eight tools of `doom mcp`, and what each one really answers when it is asked. The server runs here while the site is built."""
import contextlib, json, os, shutil, subprocess, tempfile
import examples
from common import HERE, command

@contextlib.contextmanager
def connected(folder):
    """A session with the server, as an agent has it. Gives a function that calls a tool."""
    server = subprocess.Popen([command(), "mcp", "."], cwd=folder, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8")
    def send(**message):
        server.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        server.stdin.flush()
    def call(name, **given):
        send(id=1, method="tools/call", params={"name": name, "arguments": given})
        answer = json.loads(server.stdout.readline())["result"]
        return answer.get("structuredContent") or answer["content"][0]["text"]
    try:
        send(id=0, method="initialize", params={"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "site", "version": "1"}})
        server.stdout.readline()
        send(method="notifications/initialized")
        yield call
    finally:
        server.kill()
        server.wait()

def short(text, most):
    """A text up to the last whole word that fits, and the sign that it goes on."""
    return text if len(text) <= most else text[:most].rsplit(" ", 1)[0].rstrip(",;:") + " ..."

def laid(value, inside="", most=64):
    """JSON as somebody would write it by hand: a line takes what fits into it."""
    flat = json.dumps(value, ensure_ascii=False)
    if not isinstance(value, (dict, list)) or len(inside) + len(flat) < most: return flat
    deeper, ends = inside + "  ", "{}" if isinstance(value, dict) else "[]"
    parts = [f"{json.dumps(k)}: {laid(v, deeper, most)}" for k, v in value.items()] if isinstance(value, dict) else [laid(v, deeper, most) for v in value]
    lines = [deeper]
    for i, part in enumerate(parts):
        part += "," if i < len(parts) - 1 else ""
        if lines[-1].strip() and ("\n" in part + lines[-1] or len(lines[-1]) + len(part) >= most): lines.append(deeper)
        lines[-1] += (" " if lines[-1].strip() else "") + part
    return ends[0] + "\n" + "\n".join(lines) + "\n" + inside + ends[1]

def some(found, *keys): return {k: short(found[k], 110) if isinstance(found[k], str) else found[k] for k in keys if k in found}

# What is asked, and which parts of the answer are shown. An answer is real, and only what repeats is left out.
CALLS = {
    "check": (dict(path="shop.doom"), lambda a: {"ok": a["ok"], "findings": [some(f, "line", "code", "message") for f in a["findings"]]}),
    "fix": (dict(path="shop.doom"), lambda a: {"ok": a["ok"], "written": a["written"], "fixed": [some(f, "line", "code") | {"edits": [{"new": e["new"]} for e in f["edits"]]} for f in a["fixed"]], "findings": [some(f, "line", "code") for f in a["findings"]]}),
    "format": (dict(path="hasty.doom"), lambda a: some(a, "ok", "changed", "written")),
    "test": (dict(path="hello"), lambda a: {"ok": a["ok"], "passed": a["passed"], "failed": a["failed"], "tests": [some(t, "name", "ok", "runs") for t in a["tests"]]}),
    "prove": (dict(path="size.doom"), lambda a: {"ok": a["ok"], "proofs": [some(p, "line", "what", "found", "why") for p in a["proofs"]][:2]}),
    "explain": (dict(code="B035"), lambda a: some(a, "code", "title", "why", "cwe")),
    "guide": (dict(search="live page"), lambda a: "\n\n".join(a.split("\n\n")[:3])),
    "review": (dict(path="today.doom", old="yesterday.doom"), lambda a: {"wider": a["wider"], "look": a["look"], "changes": [some(c, "kind", "what", "wider") for c in a["changes"] if c["wider"] or c["look"]]}),
}

def answers():
    """{tool: [the call, the answer]}, both as they are shown."""
    made = {}
    with tempfile.TemporaryDirectory() as folder:
        shutil.copy(os.path.join(HERE, "loop", "shop.doom"), folder)
        for name in ("size", "yesterday", "today"): shutil.copy(os.path.join(HERE, "explained", f"{name}.doom"), folder)
        with open(os.path.join(folder, "hasty.doom"), "w", encoding="utf-8", newline="\n") as fh: fh.write('module hasty\nfn main(){print( "done")}\n')
        examples.doom(folder, "new", "hello")
        with connected(folder) as call:
            for name, (given, keep) in CALLS.items():
                found = keep(call(name, **given))
                made[name] = [json.dumps({"name": name, "arguments": given}), found if isinstance(found, str) else laid(found)]
    return made

if __name__ == "__main__":
    for name, (call, answer) in answers().items(): print(call, answer[:1500], sep="\n", end="\n\n")
