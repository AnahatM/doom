"""The programs of the landing page, and what really happens when they are built, run and asked for something.

Nothing that the page shows as an answer is written by hand. Each program in site/samples runs here while the site is built, a
server on a free port of this computer and only for a moment, and so does the round of an agent in site/loop.
"""
import contextlib, http.client, json, os, re, shutil, socket, subprocess, sys, tempfile, time
from common import HERE, command, read

TOKEN = "let-me-in-0123456789"
JSON = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream", "MCP-Protocol-Version": "2025-11-25"}
ASKED = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "find_notes", "arguments": {"word": "tea"}}}
SECRETS = {"DOOM_SECRET_TOKEN": TOKEN}

def doom(folder, *words, fails=False):
    """What a command prints. It stops the build of the site if the command ends in another way than expected."""
    done = subprocess.run([command(), *words], cwd=folder, capture_output=True, encoding="utf-8", timeout=120)
    if (done.returncode != 0) != fails: sys.exit(f"doom {' '.join(words)}: {done.stdout}{done.stderr}")
    return (done.stdout + done.stderr).strip()

@contextlib.contextmanager
def served(folder):
    """A server as it runs on a computer, at a port that is free. Gives a function that asks it for something."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    source = open(os.path.join(folder, "app.doom"), encoding="utf-8").read()
    with open(os.path.join(folder, "here.doom"), "w", encoding="utf-8", newline="\n") as fh: fh.write(source.replace('"8080"', f'"{port}"'))
    doom(folder, "build", "here.doom")
    os.makedirs(os.path.join(folder, "mail"), exist_ok=True)
    server = subprocess.Popen([command(), "run", "here.doomed", "--mail-folder", "mail"], cwd=folder, env=os.environ | SECRETS, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    def ask(method, path, body=None, **headers):
        connection = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
        connection.request(method, path, body, {"Host": f"localhost:{port}", **{name.replace("_", "-"): value for name, value in headers.items()}})
        answer = connection.getresponse()
        return answer, answer.read().decode("utf-8")
    try:
        for _ in range(100):
            with contextlib.suppress(OSError):
                socket.create_connection(("127.0.0.1", port), 1).close()
                break
            time.sleep(0.1)
        yield ask
    finally:
        server.kill()
        server.wait()

status = lambda answer: f"HTTP/1.1 {answer.status} {answer.reason}"
# A random id differs each time, and the page should not.
steady = lambda text: re.sub(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", "9ec0f3b3-f660-439d-b722-1eeaf0cfe775", text)

def live(folder):
    with served(folder) as ask:
        answer, _ = ask("POST", "/notes", "text=%3Cscript%3Esteal()%3C/script%3E", Content_Type="application/x-www-form-urlencoded", Sec_Fetch_Site="same-origin")
        if answer.status != 303: sys.exit(f"the live page answered {answer.status}")
        _, page = ask("GET", "/")
    return [("# A visitor pins <script>steal()</script>\n$ curl -s localhost:8080 | grep -o '<li.*</li>'", steady(re.search(r"<li.*?</li>", page)[0]))]

def accounts(folder):
    with served(folder) as ask: answer, _ = ask("GET", "/")
    return [("# Nobody is signed in\n$ curl -i localhost:8080", f"{status(answer)}\nLocation: {answer.getheader('Location')}"), ("# What the runtime adds by itself\n$ curl -i localhost:8080 | grep -i policy", f"Content-Security-Policy:\n  {answer.getheader('Content-Security-Policy').split(';')[0]}; ...\nReferrer-Policy: {answer.getheader('Referrer-Policy')}")]

def api(folder):
    with served(folder) as ask:
        no, _ = ask("GET", "/tasks")
        _, yes = ask("GET", "/tasks", Authorization=f"Bearer {TOKEN}")
    return [("$ curl -i localhost:8080/tasks", status(no)), ('$ curl localhost:8080/tasks -H "Authorization: Bearer $TOKEN"', steady(yes))]

def tool(folder):
    with served(folder) as ask: _, text = ask("POST", "/mcp", json.dumps(ASKED), Authorization=f"Bearer {TOKEN}", **{k.replace("-", "_"): v for k, v in JSON.items()})
    found = json.loads(text)["result"]
    return [(f"# The agent asks\n{json.dumps(ASKED['params'])}", "# and gets the notes of Ann, not of Bob\n" + json.dumps(found))]

def rules(folder): return [("$ doom prove app.doom", doom(folder, "prove", "app.doom")), ("$ doom build app.doom && doom run app.doomed", doom(folder, "run", "app.doomed"))]
def refused(folder): return [("$ doom build app.doom", doom(folder, "build", "app.doom", fails=True))]
def keys(folder):
    return [("$ doom review app.doom", doom(folder, "review", "app.doom"))]

def files(folder):
    for name in ("data", "out"): os.makedirs(os.path.join(folder, name))
    with open(os.path.join(folder, "data", "sales.json"), "w", encoding="utf-8") as fh: fh.write('[{"region":"north","cents":1250},{"region":"south","cents":900}]')
    doom(folder, "run", "app.doomed", "--input", "file=sales.json")
    total = open(os.path.join(folder, "out", "total.html"), encoding="utf-8").read()
    return [("$ doom run app.doomed --input file=sales.json\n$ cat out/total.html", total), ("$ doom run app.doomed --input file=../private.json", doom(folder, "run", "app.doomed", "--input", "file=../private.json", fails=True))]

# The stone in the tab (gems.py), what is done with the program, the word below it, and where more about it is.
DONE = {"1-live": ("web", live, "docs/web#pages-that-change-without-a-reload"), "2-accounts": ("lock", accounts, "docs/accounts"), "3-api": ("link", api, "docs/api"), "4-tool": ("agent", tool, "docs/api#tools-for-agents"),
        "5-rules": ("check", rules, "docs/contracts"), "6-refused": ("stop", refused, "docs/errors#b035"), "7-keys": ("key", keys, "docs/cookbook#call-an-api-with-a-key"), "8-files": ("page", files, "docs/cookbook#read-a-json-file")}

def samples():
    """[title, what it shows, icon, program, [command, answer], more] for each program."""
    made = []
    for file in sorted(os.listdir(os.path.join(HERE, "samples"))):
        name = file.removesuffix(".doom")
        head, _, source = read(f"site/samples/{file}").partition("\n")
        title, _, says = head.removeprefix("//! ").partition(" | ")
        sign, run, more = DONE[name]
        source = source.rstrip() + "\n"
        with tempfile.TemporaryDirectory() as folder:
            with open(os.path.join(folder, "app.doom"), "w", encoding="utf-8", newline="\n") as fh: fh.write(source)
            if run is not refused: doom(folder, "build", "app.doom")
            made.append((title, says, sign, source, run(folder), more))
    return made

def loop():
    """One round of an agent: its first try, what the compiler answers, the repair, the line that needed a decision, and the review."""
    with tempfile.TemporaryDirectory() as folder:
        shutil.copy(os.path.join(HERE, "loop", "shop.doom"), folder)
        place = os.path.join(folder, "shop.doom")
        text = lambda: open(place, encoding="utf-8").read()
        first = text()
        found = json.loads(doom(folder, "check", "shop.doom", "--json", fails=True))["findings"]
        fixed = next(line for line in doom(folder, "check", "--fix", "shop.doom", fails=True).splitlines() if "fixed[" in line)
        before, after = "WHERE item = {item}", "WHERE item = {item} AND owner = {user}"
        if before not in text(): sys.exit("site/loop/shop.doom changed, and site/examples.py does not find its query any more")
        decided = text().replace(before, after)
        with open(place, "w", encoding="utf-8", newline="\n") as fh: fh.write(decided)
        last = json.loads(doom(folder, "check", "shop.doom", "--json"))
        if not last["ok"] or last["findings"]: sys.exit(f"site/loop/shop.doom is not clean at the end: {last['findings']}")
        return dict(first=first, found=found, fixed=fixed, last=text(), ok=last, review=doom(folder, "review", "shop.doom"))
