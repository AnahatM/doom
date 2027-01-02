#!/usr/bin/env python3
"""Shows site/out as its host does: with the headers of site/_headers, short addresses, compression and the page for what is not
there. For looking at the site, on this computer only.

    python3 site/serve.py [--port 9100]
"""
import argparse, fnmatch, functools, gzip, http.server, os, re
from common import OUT

TYPES = {".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".json": "application/json", ".svg": "image/svg+xml", ".txt": "text/plain", ".xml": "text/xml", ".wasm": "application/wasm",
         ".png": "image/png", ".webp": "image/webp", ".jpg": "image/jpeg", ".pdf": "application/pdf", ".woff2": "font/woff2", ".zip": "application/zip", ".mp4": "video/mp4"}
PACKED_ALREADY = (".zip", ".mp4", ".png", ".webp", ".jpg", ".pdf", ".woff2")

def rules():
    """_headers as [pattern, {name: value}]."""
    found = []
    for line in open(os.path.join(OUT, "_headers"), encoding="utf-8"):
        if line.strip() and not line[0].isspace(): found.append((line.strip(), {}))
        elif ":" in line: found[-1][1].update([[part.strip() for part in line.split(":", 1)]])
    return found

@functools.lru_cache(maxsize=None)
def packed(path, _): return gzip.compress(open(path, "rb").read(), 6)

class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        path, _, query = self.path.partition("?")
        file, moved = self.find(path)
        if moved:
            return self.answer(308, b"", {"Location": moved + ("?" + query if query else "")})
        status = 200 if file else 404
        file = file or os.path.join(OUT, "404.html")
        ending = os.path.splitext(file)[1]
        kind = TYPES.get(ending, "application/octet-stream")
        headers = {"Content-Type": kind + ("; charset=utf-8" if kind.startswith("text/") else ""), "Cache-Control": "public, max-age=0, must-revalidate"}
        for pattern, own in rules():
            if fnmatch.fnmatch(path, pattern): headers |= own
        if ending not in PACKED_ALREADY and "gzip" in self.headers.get("Accept-Encoding", ""):
            self.answer(status, packed(file, os.path.getmtime(file)), headers | {"Content-Encoding": "gzip"})
        else:
            with open(file, "rb") as fh: body = fh.read()
            # Safari plays a film only from a host that gives parts of it.
            part = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
            if part and status == 200 and int(part[1]) < len(body):
                first, last = int(part[1]), min(int(part[2] or len(body)), len(body) - 1)
                self.answer(206, body[first:last + 1], headers | {"Content-Range": f"bytes {first}-{last}/{len(body)}"})
            else: self.answer(status, body, headers | {"Accept-Ranges": "bytes"})
    do_HEAD = do_GET

    def find(self, path):
        """The file for an address, or the address that it moved to."""
        inside = os.path.normpath(os.path.join(OUT, path.lstrip("/")))
        if inside != OUT and not inside.startswith(OUT + os.sep): return None, None
        if path.endswith("/index.html"): return None, path.removesuffix("index.html")
        if path.endswith(".html") and os.path.isfile(inside): return None, path.removesuffix(".html")
        if path.endswith("/"): return (index if os.path.isfile(index := os.path.join(inside, "index.html")) else None), None
        if os.path.isdir(inside): return None, path + "/"
        return next((f for f in (inside, inside + ".html") if os.path.isfile(f)), None), None

    def answer(self, status, body, headers):
        self.send_response(status)
        for name, value in headers.items(): self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD": self.wfile.write(body)

    def log_message(self, *_): pass

if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=9100)
    port = ap.parse_args().port
    print(f"http://localhost:{port}/")
    http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
