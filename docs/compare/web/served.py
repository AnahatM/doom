"""The site as a real program in Python is served: Starlette behind uvicorn, with as many processes as Doom has workers.
Each process has one connection. The functions are `async` and ask the database directly, because so short a query is over
before another thread could take it; with threads it took longer."""
import os, sqlite3, sys, uuid
from html import escape
import uvicorn
from starlette.applications import Starlette
from starlette.responses import HTMLResponse
from starlette.routing import Route

def connect():
    # None: a query that only reads has no transaction around it.
    db = sqlite3.connect(os.environ["PEOPLE"], isolation_level=None)
    db.execute("PRAGMA journal_mode = WAL")
    return db

async def hello(request): return HTMLResponse("<p>hello</p>")

async def people(request):
    city = request.path_params["city"]
    rows = db.execute("SELECT id, name, city FROM people WHERE city = ? LIMIT 20", (city,))
    return HTMLResponse(f"<h1>{escape(city)}</h1><ul>" + "".join(f'<li><a href="/person/{escape(i)}">{escape(n)}</a> {escape(c)}</li>' for i, n, c in rows) + "</ul>")

if __name__ == "__main__":
    os.environ["PEOPLE"] = sys.argv[1]
    db = connect()
    db.execute("BEGIN")
    db.execute("CREATE TABLE people (id TEXT PRIMARY KEY, name TEXT, city TEXT)")
    db.execute("CREATE INDEX by_city ON people (city)")
    for n in range(1000): db.execute("INSERT INTO people VALUES (?, ?, ?)", (str(uuid.uuid4()), f"Person {n} <b>", f"city{n % 50}"))
    db.execute("COMMIT")
    uvicorn.run("served:app", app_dir=os.path.dirname(os.path.abspath(__file__)), host="127.0.0.1", port=18088, workers=min(8, os.cpu_count()), access_log=False, log_level="error")
elif "PEOPLE" in os.environ:
    db = connect()
    app = Starlette(routes=[Route("/hello", hello), Route("/people/{city}", people)])
