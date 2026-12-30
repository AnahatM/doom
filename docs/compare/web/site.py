import sqlite3, sys, uuid
from html import escape
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import unquote
db = sqlite3.connect(":memory:")
db.execute("CREATE TABLE people (id TEXT PRIMARY KEY, name TEXT, city TEXT)")
db.execute("CREATE INDEX by_city ON people (city)")
for n in range(1000): db.execute("INSERT INTO people VALUES (?, ?, ?)", (str(uuid.uuid4()), f"Person {n} <b>", f"city{n % 50}"))
class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/hello": page = "<p>hello</p>"
        elif self.path.startswith("/people/"):
            city = unquote(self.path[8:])
            rows = db.execute("SELECT id, name, city FROM people WHERE city = ? LIMIT 20", (city,))
            page = f"<h1>{escape(city)}</h1><ul>" + "".join(f'<li><a href="/person/{i}">{escape(n)}</a> {escape(c)}</li>' for i, n, c in rows) + "</ul>"
        else: self.send_error(404); return
        body = page.encode()
        self.send_response(200); self.send_header("Content-Type", "text/html; charset=utf-8"); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
HTTPServer(("127.0.0.1", 18082), Site).serve_forever()
