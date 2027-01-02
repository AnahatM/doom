"""The diagrams of glass, as HTML. scene.js puts a body behind everything with data-glass and runs fibres between the parts."""
import html

def body(kind, name, inside="", sign="", tone="", tag="div", look="", dark=False):
    more = (f' data-sign="{sign}"' if sign else "") + (f' data-tone="{tone}"' if tone else "") + (" data-dark" if dark else "") + (f' class="{look}"' if look else "")
    return f'<{tag} data-glass="{kind}" data-part="{name}"{more}>{inside}</{tag}>'

def part(name, label, sign, kind="station", tone="", about=""):
    """A body with its name below it."""
    return f'<div class="part">{body(kind, name, "", sign, tone, "i")}<b>{label}</b>{f"<small>{about}</small>" if about else ""}</div>'

def scene(ways, inside, look="", play="", below=""):
    plays = f' data-play="{play}"' if play else ""
    return f'<div class="scene {look}" data-scene data-ways="{html.escape(ways)}"{plays}>{inside}</div>{f"<p class=below-of>{below}</p>" if below else ""}'

code = lambda text: f"<code>{html.escape(text)}</code>"

def circle():
    return scene("save>check check>test test>run run>save:over", '<div class="line-of">' + "".join(part(n.lower(), n, "tick") for n in ("Save", "Check", "Test", "Run")) + "</div>", "rounds", below="The last good version stays up")

def audit():
    """What doom-audit does, from the map of an app to the report."""
    steps = (("map", "Map", "world", "every entrance"), ("hunt", "Hunt", "ask", "one check after the other"), ("refute", "Refute", "cross", "what makes it wrong?"), ("rate", "Rate", "scales", "three questions"), ("report", "Report", "lines", "and what was not checked"))
    return scene("map>hunt hunt>refute refute>rate rate>report", '<div class="line-of">' + "".join(part(n, name, sign, about=about) for n, name, sign, about in steps) + "</div>", "rounds")

def repair():
    return scene("old>fix fix>new", body("plate", "old", code("\"... = '\" + name") + "<b>B020</b>", tone="refused", look="strip struck") + body("station", "fix", "", "stamp", "repaired", look="small-one") + body("plate", "new", code('"... = {name}"') + "<b>ok</b>", look="strip"), "repairs")

def signed():
    return scene("source>server server>sealed", '<div class="line-of">' + part("source", "Your source", "lines", "sheet") + f'<div class="part">{body("block", "server", "<b>Your server</b><span>builds it again</span><span>adds its limits</span>", look="server")}</div>' + part("sealed", "Signed, it runs", "tick") + "</div>", "ships")

def labels():
    left = f'<div class="stack-of sources"><div><small>From a visitor</small>{body("plate", "name", code("name"), tone="untrusted", look="value")}</div><div><small>From the server</small>{body("plate", "key", code("API_KEY"), tone="secret", look="value")}</div></div>'
    middle = f'<div class="stack-of joined">{body("hex", "join", "", "plus", look="small-one")}{body("plate", "message", code("message"), tone="secret", look="value")}<small>keeps both labels</small></div>'
    ends = "".join(body("plate", name.lower(), f"<b>{name}</b><span>{says}</span>", tone=tone, look="end", dark=tone == "refused") for name, says, tone in (("SQL", "refused", "refused"), ("Page", "refused", "refused"), ("Log", "[REDACTED]", "repaired")))
    return scene("name>join key>join join>message message>sql message>page message>log", left + middle + f'<div class="stack-of ends">{ends}</div>', "labelled", play="name+key join message sql+page+log")

small = lambda name, sign, tone="": body("station", name, "", sign, tone, "i", "small-one")
def row(name, label, says="", tone="", dark=False, look="end"): return body("plate", name, f"<b>{label}</b>" + (f"<span>{says}</span>" if says else ""), tone=tone, look=look, dark=dark)
def listed(*rows): return '<div class="stack-of ends">' + "".join(rows) + "</div>"
def wave(inside, look, below=""): return f'<div class="scene {look}" data-scene data-wave>{inside}</div>{f"<p class=below-of>{below}</p>" if below else ""}'

def query():
    return scene("statement>db value>db", listed(body("plate", "statement", code("... WHERE name = ?"), look="end"), body("plate", "value", code("' OR 1=1 --"), tone="untrusted", look="end")) + part("db", "Database", "rings"), "two-of", below="The value travels apart from the statement")

def files():
    return wave(listed(row("data", code("data/"), "read"), row("out", code("out/"), "write"), row("keys", code("../keys/"), "no", "refused", True), row("users", code("C:/Users/"), "no", "refused", True)), "lone")

def key():
    return scene("program>gate gate>api", '<div class="line-of">' + part("program", "Your program", "lines", "sheet") + part("gate", "The key is added", "key", tone="secret") + part("api", "One server", "world") + "</div>", "ships even")

def owner():
    return wave(listed(row("a", "Assam, 250 g", "you"), row("b", "Oolong, 100 g", "Bob", "refused", True), row("c", "Green tea, 1 kg", "you"), row("d", "Chai, 500 g", "Eve", "refused", True)), "lone")

def doors():
    return wave('<div class="line-of">' + part("public", "public", "tick") + part("login", "login", "lock", tone="repaired") + part("guard", "guard", "key", tone="secret") + "</div>", "lone wide")

def account():
    digits = "".join(body("plate", f"n{i}", n, tag="i", look="digit") for i, n in enumerate("418207"))
    return scene("", f'<div class="form-of"><span>Name</span>{body("plate", "name", code("ann"), look="end")}<span>Password</span>{body("plate", "password", "&bull;" * 9, look="end")}<span>Code</span><div class="digits">{digits}</div></div>' + small("in", "tick"), "signing", play="name password " + " ".join(f"n{i}" for i in range(6)) + " in")

def columns(heights, name="c"): return '<div class="columns-of">' + "".join(body("block", f"{name}{i}", tag="i", look=f"h{h}") for i, h in enumerate(heights)) + "</div>"

def ui():
    return wave(columns((3, 5, 4, 7, 6, 9)) + listed(row("x", "Assam", "sent"), row("y", "Oolong", "open", "repaired"), row("z", "Chai", "sent")), "two-of")

def upload():
    return scene("one>jpeg two>program", f'<div class="grid-of">{body("sheet", "one", "", "lines", look="page-one")}{row("jpeg", code("FF D8 FF"), "a JPEG")}{body("sheet", "two", "", "lines", "refused", look="page-one")}{row("program", code("4D 5A 90"), "a program", "refused", True)}</div>', "lone", play="one+two jpeg+program", below="Both are called photo.jpg")

def clock():
    return scene("clock>first clock>day clock>second", '<div class="stack-of middle">' + body("station", "clock", "", "clock", tag="i", look="large-one") + "</div>" + listed(row("first", code("03:00"), "report"), row("day", "one day later"), row("second", code("03:00"), "report")), "two-of", play="clock first day second")

def table():
    rows = "".join(f"<tr><td>{a}</td><td>{b}</td></tr>" for a, b in (("Assam", "1180"), ("Oolong", "760"), ("Chai", "540")))
    return scene("statement>found", f'{body("block", "table", f"<table><tr><th>name</th><th>cents</th></tr>{rows}</table>", look="table-of")}' + listed(body("plate", "statement", code("SELECT nam, cents FROM products"), look="end"), row("found", "B046", "no column 'nam' in products", "refused")), "two-of roomy", play="table statement found", below="Found before it runs, on your own tables")

def typed():
    return wave(listed(row("city", code('"city": "Oslo"'), "Str"), row("degrees", code('"degrees": -4'), "Int"), row("wind", code('"wind": "strong"'), "not an Int", "refused", True)), "lone")

def described():
    return scene("get>api post>api delete>api", listed(row("get", code("GET")), row("post", code("POST")), row("delete", code("DELETE"))) + part("api", "OpenAPI 3.1", "lines", "sheet"), "two-of", play="get+post+delete api")

def agent():
    return scene("agent>reads agent>writes reads>notes", part("agent", "Agent", "agent") + listed(row("reads", "reads", "yes"), row("writes", "writes", "no", "refused", True)) + part("notes", "Notes", "rings"), "three-of", play="agent reads+writes notes")

def model():
    return scene("asked>model model>answer", body("plate", "asked", "<b>Sort this letter</b>", look="end") + part("model", "The model", "agent") + body("plate", "answer", "<b>Complaint</b><span>untrusted</span>", tone="untrusted", look="end"), "stacked")

def enum():
    return wave('<div class="line-of">' + part("open", "Open", "") + part("paid", "Paid(Int)", "", "block") + part("closed", "Closed(Str, Int)", "", "prism") + "</div>", "lone wide")

def missing():
    return scene("option>some option>none", body("hex", "option", "<b>Option</b>", look="choice") + listed(row("some", code('some("tea")')), row("none", code('none => ""'), tone="repaired")), "two-of", play="option some+none")

def hundred():
    return wave('<div class="hundred">' + "".join(body("plate", f"r{i}", tag="i") for i in range(100)) + "</div>", "lone wide", "100 runs, each time with other values. All passed")

def review():
    return wave(listed(row("w1", "WIDER", "may read invoices/", "refused"), row("w2", "WIDER", "a page for everyone", "refused"), row("l", "LOOK", "SQL that is new", "repaired")), "lone", "4 other changes, none of them wider")

def editor():
    return scene("line>error", body("block", "line", code("WHERE id = {id}"), look="screen") + body("plate", "error", "<b>B035</b><span>whose order is it?</span>", tone="refused", look="end"), "stacked")

def health():
    return wave(columns((3, 4, 4, 6, 5, 7, 6, 8, 7, 6, 8, 9)), "lone wide", "Requests a second")

DRAWN = {f.__name__: f for f in (circle, repair, signed, labels, query, files, key, owner, doors, account, ui, upload, clock, table, typed, described, agent, model, enum, missing, hundred, review, editor, health)}
