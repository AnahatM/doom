"""A mail server for conformance cases, on this computer only. It takes mail as a real one does, or lies in one of
the ways named in WAYS. It also shows codes as an authenticator app does (RFC 6238)."""
import base64, email, email.policy, hashlib, hmac, itertools, os, random, re, socket, ssl, struct, tempfile, threading, time

# The certificates of the tests of the runtime. They are good for good.example and 127.0.0.1, and nobody else believes them.
CERTIFICATES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "crates", "doom-vm", "testdata")
ROOT = os.path.join(CERTIFICATES, "root.der")
USER, PASSWORD = "notes@example.com", "the mail password"
# The cases of several suites run at once, so each takes the next free port of these.
PORTS = itertools.cycle(random.sample(range(9900, 10000), 100))
WAYS = {
    "tls": "takes mail, encrypted from the start",
    "starttls": "takes mail after STARTTLS",
    "login": "knows AUTH LOGIN and not AUTH PLAIN",
    "no-login": "offers no way to sign in",
    "no-starttls": "does not offer STARTTLS, as if somebody in between had taken it out",
    "starttls-refused": "offers it and then refuses",
    "injected": "somebody in between adds answers behind the one to STARTTLS",
    "clear": "answers in the clear on a port that has to be encrypted",
    "other": "has the certificate of another server",
    "expired": "has a certificate that is over",
    "selfsigned": "vouches for itself",
    "silent": "takes the connection and says nothing",
    "endless": "never ends its greeting",
    "long-line": "sends a line without an end",
    "nonsense": "speaks another language",
    "mixed": "answers with lines of different codes",
    "password-refused": "does not accept the password",
    "sender-refused": "takes no mail from this address",
    "person-refused": "takes no mail for this person",
    "busy-once": "refuses the first mail for a moment",
    "breaks-off": "hangs up in the middle of a mail, once",
}

def identity(name):
    """What a server shows that has this certificate."""
    read = lambda file: open(os.path.join(CERTIFICATES, file), "rb").read()
    key = "\n".join(re.findall(".{1,64}", base64.b64encode(read("leaf.key.der")).decode()))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    with tempfile.TemporaryDirectory() as d:
        # Python takes them only from a file, and in this form.
        path = os.path.join(d, "both")
        with open(path, "w") as f: f.write(ssl.DER_cert_to_PEM_cert(read(name + ".der")) + f"-----BEGIN PRIVATE KEY-----\n{key}\n-----END PRIVATE KEY-----\n")
        context.load_cert_chain(path)
    return context

def code(secret, step=0):
    """What an app shows for this secret now, or so many steps of 30 seconds later."""
    mac = hmac.new(base64.b32decode(secret), struct.pack(">Q", int(time.time()) // 30 + step), hashlib.sha1).digest()
    at = mac[-1] & 15
    return f"{(struct.unpack('>I', mac[at:at + 4])[0] & 0x7fffffff) % 1000000:06d}"

class Mailbox:
    def __init__(self, way):
        assert way in WAYS, f"there is no mail server that is {way!r}"
        self.identity = identity(way if way in ("other", "expired", "selfsigned") else "good")
        self.way, self.mails, self.clear, self.connections, self.changed = way, [], [], 0, threading.Condition()
        for port in itertools.islice(PORTS, 100):
            try: self.listener = socket.create_server(("127.0.0.1", port)); break
            except OSError: continue
        self.port = str(self.listener.getsockname()[1])
        threading.Thread(target=self.serve, daemon=True).start()

    def close(self):
        # Linux keeps the port as long as the other thread waits at it.
        try: self.listener.shutdown(socket.SHUT_RDWR)
        except OSError: pass
        self.listener.close()

    def serve(self):
        while True:
            try: conn, _ = self.listener.accept()
            except OSError: return
            self.connections += 1
            threading.Thread(target=self.connection, args=(conn,), daemon=True).start()

    def tls(self, conn):
        return self.identity.wrap_socket(conn, server_side=True)

    def connection(self, conn):
        with conn:
            conn.settimeout(20)
            try: self.talk(conn)
            except (OSError, ssl.SSLError, ValueError): pass

    def talk(self, conn):
        way = self.way
        if way == "silent": time.sleep(60); return
        if way in ("starttls", "no-starttls", "starttls-refused", "injected"):
            lines = self.lines(conn, self.clear)
            conn.sendall(b"220 mail.example ready\r\n")
            for line in lines:
                if line.startswith("EHLO"): conn.sendall(b"250-mail.example\r\n250-SIZE 1000000\r\n250" + (b" AUTH PLAIN\r\n" if way == "no-starttls" else b" STARTTLS\r\n"))
                elif line == "STARTTLS":
                    if way == "starttls-refused": conn.sendall(b"454 not now\r\n"); continue
                    conn.sendall(b"220 go on\r\n" + (b"250-mail.example\r\n250 AUTH PLAIN\r\n235 welcome\r\n" if way == "injected" else b""))
                    break
                else: conn.sendall(b"250 ok\r\n")
            else: return
            conn = self.tls(conn)
        elif way == "clear":
            conn.sendall(b"220 mail.example ready\r\n")
            for _ in self.lines(conn, self.clear): conn.sendall(b"250 AUTH PLAIN\r\n")
            return
        else: conn = self.tls(conn)
        self.encrypted(conn, starttls=way in ("starttls", "injected"))

    def lines(self, conn, record):
        """The lines that the client sends, which are also kept."""
        data = b""
        while True:
            while b"\r\n" not in data:
                more = conn.recv(65536)
                if not more: return
                data += more
                if data[:1] == b"\x16": record.append("TLS"); return
            line, _, data = data.partition(b"\r\n")
            record.append(line.decode("utf-8", "replace"))
            yield record[-1]

    def encrypted(self, conn, starttls):
        way, say = self.way, lambda text: conn.sendall(text.encode() + b"\r\n")
        if way == "endless":
            while True: say("220-" + "x" * 60)
        if way == "long-line":
            while True: conn.sendall(b"2" * 60000)
        if way == "nonsense": say("HTTP/1.1 200 OK"); return
        if way == "mixed": say("220-one\r\n250 two"); return
        if not starttls: say("220 mail.example ready")
        kept, to, sender = [], None, None
        lines = self.lines(conn, kept)
        for line in lines:
            verb = line.split(":")[0].upper()
            if verb.startswith("EHLO"): say("250-mail.example\r\n250 " + {"login": "AUTH LOGIN XOAUTH2", "no-login": "SIZE 1000000"}.get(way, "AUTH PLAIN LOGIN"))
            elif verb.startswith("AUTH PLAIN"):
                good = base64.b64decode(line.split(" ")[2]).decode() == f"\0{USER}\0{PASSWORD}" and way != "password-refused"
                say("235 welcome" if good else "535 who are you?")
                if not good: return
            elif verb == "AUTH LOGIN":
                say("334 VXNlcm5hbWU6"); user = base64.b64decode(next(lines)).decode()
                say("334 UGFzc3dvcmQ6"); word = base64.b64decode(next(lines)).decode()
                say("235 welcome" if (user, word) == (USER, PASSWORD) else "535 who are you?")
            elif verb == "MAIL FROM": sender = line[11:-1]; say("550 not you" if way == "sender-refused" else "250 ok")
            elif verb == "RCPT TO": to = line[9:-1]; say("550 nobody" if way == "person-refused" else "451 later" if way == "busy-once" and self.connections == 1 else "250 ok")
            elif verb == "DATA":
                say("354 go on")
                body = []
                for text in lines:
                    if way == "breaks-off" and self.connections == 1: return
                    if text == ".": break
                    body.append(text[1:] if text.startswith(".") else text)
                self.keep(sender, to, "\r\n".join(body) + "\r\n")
                say("250 taken")
            elif verb == "QUIT": say("221 bye"); return
            else: say("500 what?")

    def keep(self, sender, to, raw):
        found = email.message_from_string(raw, policy=email.policy.default)
        with self.changed:
            self.mails.append({"from": sender, "to": to, "subject": str(found["Subject"]), "body": found.get_content().replace("\r\n", "\n").rstrip("\n"),
                               "kind": found.get_content_type(), "headers": sorted(found.keys()), "header_to": str(found["To"]), "header_from": str(found["From"])})
            self.changed.notify_all()

    def wait(self, number, seconds=15):
        """The mail with this number, or None if it does not come."""
        with self.changed:
            self.changed.wait_for(lambda: len(self.mails) >= number, seconds)
            return self.mails[number - 1] if len(self.mails) >= number else None

    def wrong(self, wanted):
        """Why what came is not what a case expects, or None."""
        if "mails" in wanted:
            for n, w in enumerate(wanted["mails"], 1):
                found = self.wait(n)
                if not found: return f"mail {n} did not come"
                for key, value in w.items():
                    if key == "like":
                        if not re.search(value, found["body"]): return f"mail {n} has the body {found['body']!r}, expected something like {value!r}"
                    elif found[key] != value: return f"mail {n} has the {key} {found[key]!r}, expected {value!r}"
            time.sleep(0.3)
            if len(self.mails) != len(wanted["mails"]): return f"{len(self.mails)} mails came, expected {len(wanted['mails'])}"
        if "clear" in wanted and self.clear != wanted["clear"]: return f"in the clear came {self.clear!r}, expected {wanted['clear']!r}"
        if "connections" in wanted and self.connections != wanted["connections"]: return f"{self.connections} connections, expected {wanted['connections']}"
