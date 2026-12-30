# Web programs

```
module orders
needs db, http.serve("8080"), secrets("ANN_PASSWORD")

login "/login" => account, sign_in

route GET "/orders" login => list
route GET "/orders/{id}" login => show

struct Account { hash: Str }
struct Order { id: Id, item: Str }

fn account(name: Str) -> Option[Str] {
    for found in db.query[Account]("SELECT hash FROM accounts WHERE name = {name}") { return some(found.hash) }
    return none
}

fn sign_in(form: Html) -> Html { return html("<h1>Sign in</h1>{form}") }

fn list(req: Request, user: Str) -> Json {
    return json(db.query[Order]("SELECT id, item FROM orders WHERE owner = {user}"))
}

fn show(req: Request, user: Str) -> Json {
    let text = match req.path["id"] { some(part) => part, none => "" }
    match id.parse(text) {
        some(id) => { return json(db.query[Order]("SELECT id, item FROM orders WHERE id = {id} AND owner = {user}")) }
        none => { return json("no such order") }
    }
}

fn order(owner: Str, item: Str) {
    let id = id.new()
    db.exec("INSERT INTO orders (id, owner, item) VALUES ({id}, {owner}, {item})")
}

fn main() {
    let hash = password.hash(secret("ANN_PASSWORD"))
    db.exec("CREATE TABLE accounts (name TEXT, hash TEXT)")
    db.exec("INSERT INTO accounts VALUES ('ann', {hash})")
    db.exec("CREATE TABLE orders (id TEXT PRIMARY KEY, owner TEXT, item TEXT)")
    order("ann", "tea")
    order("bob", "jam")
}
```

A route says `public`, `login`, or `guard(...)` for programs that call with a token. Without `owner = {user}` this program
does not compile, because anyone could change the address and read the order of somebody else. It does not compile with `id
INTEGER PRIMARY KEY` either: with orders 1, 2, 3 one forgotten check would let a script read them all. `Id` is a random
UUID that Doom makes, so there is nothing to count through.

The program says where a password hash is stored, and Doom does the rest: the form, the check, the cookie, the end of a
session and the slowing down of guesses. The program never sees a password at log-in, so it cannot leak one. The server also
refuses forms sent by other web sites, sets the security headers, limits every request and undoes the database changes of
one that fails halfway. None of that can be switched off.

It listens on this computer only; `doom run --listen <address> --host <name>` opens it to others, behind a proxy that adds
HTTPS. The log-in needs HTTPS on any address but `localhost`. `examples/notes.doom` is a complete program with accounts, and
`examples/guestbook.doom` one with a public page.

To call other servers, declare them. A key goes only to the server it is declared for, and the program never holds it:

```
needs net("https://api.example.com"), net.key("https://api.example.com Authorization: Bearer <API_KEY>")

let r = http.get("https://api.example.com/users/{id}")
```

A server that cannot be reached stops the program, or the one request that needed it. Where the program should go on, ask with
`http.try_get` or `http.try_post`, which give an `Option[Response]`:

```
let page = match http.try_get("https://api.example.com/news") { some(r) => r.body, none => "No news today." }
```

`none` stands for every way in which the other server can fail: no such name, no connection, no time left, a wrong certificate, a
broken answer. The reason is in the audit as `http.failed`. A status such as 500 is an answer, so look at `r.status` too. What
the program itself does wrong still stops it, and so does an answer that is too large.

`json.read[T](r.body)` reads what others write: it ignores fields you did not ask for, and gives `none` for what does not fit.
`json.parse[T]` stops the program at any difference, which is right for data of your own. The
[cookbook](cookbook.md#read-an-api-that-may-be-down) has a whole program.

## Pictures and downloads

```
module shop
needs http.serve("8080"), fs.read("pictures/")

route GET "/" public => home
route GET "/pictures/{name}" public => picture

fn main() {}

fn home(req: Request) -> Html { return html("<img src=\"/pictures/tea.jpg\" alt=\"A cup of tea\">") }

fn picture(req: Request) -> Answer {
    let name = match req.path["name"] { some(n) => n, none => "" }
    return file("pictures/{name}")
}
```

`file` sends a file from a folder that the module may read, and has all rules of `fs.read`: nothing leads out of the folder, and behind a
log-in the name has to use who is signed in. The program does not see what is in the file. It cannot say what the file is either; the
ending does:

| Endings | The browser |
| --- | --- |
| `png` `jpg` `jpeg` `gif` `webp` `avif` `ico` `mp3` `mp4` `webm` `woff2` | shows or plays it |
| `svg` `pdf` `txt` `csv` `json` `zip` | stores it. An `svg` in an `<img>` is still shown |

Any other ending, a missing file, a folder and a hidden file get status 404. So a page or a script never comes from a file, also if a
visitor was able to put one there. A file has at most 16 MiB, and the visitor 30 seconds to take it. Pages of Doom show pictures; a film,
a sound or a font is there for a link or another program, because the security headers let no page load one.

## What the log-in does

| Danger | What Doom does |
| --- | --- |
| A session is guessed, or read from the server | The cookie holds 32 random bytes. The server keeps only their SHA-256 |
| A session is read by a script, or sent in the clear | `__Host-doom`, `Secure`, `HttpOnly`, `SameSite=Lax` |
| A session is planted before the log-in | Every log-in begins a new one |
| A session is left open | It ends after 30 minutes without a request, and after 8 hours in any case |
| A stolen account gets a new password | `account` is asked again at every request, and old sessions end |
| Somebody finds out who has an account | A wrong name and a wrong password take the same work and get the same answer |
| Passwords are guessed | After 5 wrong ones each try waits, from 1 minute up to 1 hour. A browser that signed in before has a count of its own, so strangers lock nobody out |
| Stored passwords leak | Argon2id with fixed settings, and at least 15 characters |

## What every answer has

A strict `Content-Security-Policy` without scripts, `nosniff`, `no-store` and the cross-origin headers. Requests that change
something and come from another site get 403 before any code runs. Requests that two readers could understand differently get
400. A request that fails halfway changes nothing in the database.

[SPEC.md](../SPEC.md) has all rules in section 14.3, and those for calling other servers in 14.4.
