# Web programs

After this page you can write a server: pages that only the right people see, forms, pictures and uploads, pages that change by themselves, and work
that is done at night.

```
module orders
needs db, http.serve("8080")

login "/login" accounts => frame

route GET "/" login => home
route POST "/" login => add
route GET "/orders/{id}" login => show

struct Order { id: Id, item: Str }

migrate "001 orders" {
    db.exec("CREATE TABLE orders (id TEXT PRIMARY KEY, owner TEXT NOT NULL, item TEXT NOT NULL)")
}

fn main() { account.create(input("name"), input("password")) }

fn frame(title: Str, body: Html) -> Html {
    return html("<!DOCTYPE html><html lang=\"en\"><head><title>{title}</title></head><body><h1>{title}</h1>{body}</body></html>")
}

fn home(req: Request, user: Str) -> Html {
    let orders = db.query[Order]("SELECT id, item FROM orders WHERE owner = {user}")
    let items = [html("<li><a href=\"/orders/{o.id}\">{o.item}</a></li>") for o in orders]
    return frame("Your orders", html("""
        <ul>{items}</ul>
        <form method="post" action="/"><label>Order <input name="item" required></label> <button>Send</button></form>
        """))
}

fn add(req: Request, user: Str) -> Answer {
    let id = id.new()
    let item = req.form["item"] ?? ""
    db.exec("INSERT INTO orders (id, owner, item) VALUES ({id}, {user}, {item})")
    return redirect("/")
}

fn show(req: Request, user: Str) -> Answer {
    let missing = not_found(frame("Not found", html("<p>There is no such order.</p>")))
    let id = id.parse(req.path["id"] ?? "") else { return missing }
    for order in db.query[Order]("SELECT id, item FROM orders WHERE id = {id} AND owner = {user}") {
        return page(frame(order.item, html("<p>It is on its way.</p>")))
    }
    return missing
}
```

```
doom build orders.doom
doom run orders.doomed --db orders.db --input name=ann --input "password=tea with a little milk"
```

Then open <http://localhost:8080/> and sign in as `ann`.

- **Every route says who may use it:** `public`, `login`, or `guard(...)` for programs that call with a token. There is no page that is open by accident.
- **A query with something from the request says whose data it wants.** Without `owner = {user}` this program does not compile, because anyone could change the address and read the
  order of somebody else. It does not compile with `id INTEGER PRIMARY KEY` either: with orders 1, 2, 3 one forgotten check would let a script read them
  all. `Id` is a random UUID that Doom makes, so there is nothing to count through.
- **A GET route changes nothing.** What changes something is a `POST`, and answers with `redirect`, so that a reload does not send the form again.
- **Doom keeps the accounts:** the form, the check, the cookie, the end of a session and the slowing down of guesses. The program never sees a password at
  log-in, so it cannot leak one. [Accounts and e-mail](accounts.md) adds a second factor, joining by e-mail and links for a lost password.
- **`migrate` makes the tables** once for each database, before the server starts. [Tables, queries and changes](database.md) says how to change them later.

The server also refuses forms that other web sites send, sets the security headers, limits every request and undoes the database changes of one that
fails halfway. None of that can be switched off.

It listens on this computer only. `doom run --listen <address> --host <name>` opens it to others, behind a proxy that adds HTTPS, which the log-in needs on
any address but `localhost`. [Running a program for others](running.md) has the files for that.

| More about | Is in |
| --- | --- |
| whole pages with tables, forms, dialogs and charts, without HTML by hand: `doom add ui` | [Pages with `ui`](ui.md) |
| routes that take JSON, a description as OpenAPI, tools for AI agents | [JSON, OpenAPI and tools for agents](api.md) |
| asking AI models | [Asking AI models](ai.md) |

## Records that belong to everybody

On most pages people see what is theirs. A club library is different: every member sees every book. Say so with `shared`, behind `login` or the guard:

```
module books
needs db, http.serve("8080")

login "/login" accounts => frame

route GET "/" login shared => list
route POST "/books/{id}/borrow" login shared => borrow
route POST "/books/{id}/return" login => give_back

struct Book { id: Id, title: Str, reader: Option[Str] }

migrate "001 books" { db.exec("CREATE TABLE books (id TEXT PRIMARY KEY, title TEXT NOT NULL, reader TEXT)") }

fn main() { account.create(input("name"), input("password")) }

fn frame(title: Str, body: Html) -> Html { return html("<title>{title}</title><h1>{title}</h1>{body}") }

fn list(req: Request, user: Str) -> Html {
    let part = req.query["q"] ?? ""
    let books = db.query[Book]("SELECT id, title, reader FROM books WHERE instr(title, {part}) > 0")
    let items = [html("<li>{b.title}</li>") for b in books]
    return frame("Books", html("<ul>{items}</ul>"))
}

fn borrow(req: Request, user: Str) -> Answer {
    let id = id.parse(req.path["id"] ?? "") else { return redirect("/") }
    db.exec("UPDATE books SET reader = {user} WHERE id = {id} AND reader IS NULL")
    return redirect("/")
}

fn give_back(req: Request, user: Str) -> Answer {
    let id = id.parse(req.path["id"] ?? "") else { return redirect("/") }
    db.exec("UPDATE books SET reader = NULL WHERE id = {id} AND reader = {user}")
    return redirect("/")
}
```

`shared` means that a query may use the request without the name of who asks. Use it where all who are signed in really see or change the same records, and
leave it out where something belongs to one person: without it Doom refuses a `give_back` that forgets `reader = {user}`.

## Fields, links and previews

```
module shop
needs http.serve("8080")

route GET "/teas/{tea}" public => show

struct Field { name: Str, hint: Option[Str], must: Bool }

enum Size { Small, Large }

fn main() {}

fn input_of(f: Field) -> Html {
    return html("<input name=\"{f.name}\" placeholder=\"{f.hint}\" required=\"{f.must}\">")
}

fn choice(size: Size, chosen: Size) -> Html {
    let name = Size.name(size)
    let on = size == chosen
    return html("<option selected=\"{on}\">{name}</option>")
}

fn link(url: Str, text: Str) -> Html { return html("<a href=\"{url}\">{text}</a>") }

fn show(req: Request) -> Html {
    let tea = req.path["tea"] ?? ""
    let fields = [
        input_of(Field { name: "name", hint: none, must: true }),
        input_of(Field { name: "note", hint: some("a gift?"), must: false })
    ]
    let sizes = [choice(size, Size.Large) for size in Size.all()]
    let next = link(text.url("/teas/{tea}/reviews"), "Reviews")
    return html("""
        <!DOCTYPE html><html><head><title>{tea}</title><meta name="description" content="Order {tea} here"></head>
        <body><form>{fields}<select name="size">{sizes}</select></form>{next}</body></html>
        """)
}
```

- `required`, `checked`, `selected`, `disabled`, `readonly`, `multiple`, `open`, `hidden` and some more say something by being there. Browsers read
  `required="false"` as required, so the value is a Bool, and `false` leaves the attribute out.
- In every other attribute that takes a value, `none` leaves it out. `some(x)` is written and checked like `x`. A list does not build there.
  Write `let all = text.join(classes, " ")`, and then `class="{all}"`.
- `text.url` makes an address of your own server as a text, for a function that writes the link. Each value is one piece of it, as in
  `href="/teas/{tea}"`: a visitor who sends `../admin` gets a link to a tea of that name. If a value cannot stand there, such as `..` alone, the text is
  `about:invalid`, which leads nowhere.
- A value may stand in the `content` of a `<meta>` that has a literal name such as `description`, `author`, `keywords`, `og:title`, `og:description` or
  `og:image`, for search engines and for previews of links. A `<meta>` that can send visitors away or change the rules of the page takes no value.

## Pages that change without a reload

```
module queue
needs db, http.serve("8080")

route GET "/" public live "10s" => home
route POST "/" public live => add

struct Item { id: Id, name: Str }

fn main() { db.exec("CREATE TABLE IF NOT EXISTS items (id TEXT PRIMARY KEY, name TEXT)") }

fn home(req: Request) -> Html {
    let items = db.query[Item]("SELECT id, name FROM items")
    let rows = [html("<li id=\"item-{i.id}\">{i.name}</li>") for i in items]
    return html("""
        <!DOCTYPE html><html lang="en"><head><title>Queue</title></head><body><main tabindex="-1">
        <form method="post" action="/"><label>Name <input name="name" required></label> <button>Add</button></form>
        <ul>{rows}</ul></main></body></html>
        """)
}

fn add(req: Request) -> Answer {
    let id = id.new()
    let name = req.form["name"] ?? ""
    db.exec("INSERT INTO items (id, name) VALUES ({id}, {name})")
    return redirect("/")
}
```

`live` is all there is to write. The form, and links to the same page such as `/?sort=name`, then change only what is different: scrolling, focus, typed text
and open windows stay. With `live "10s"` the page also asks for itself while somebody looks at it, from every 10 seconds to once a day. The
program is the same as without the word, and so is the page for a browser without JavaScript.

- Write `live` on the GET route of the page and on the POST routes of its forms. A form of another route works as ever, with a reload.
- After a POST answer with `redirect` if it worked, and with the page and its errors if not. The first closes the dialog around the form, the
  second leaves it open and moves the focus to the element with `autofocus`.
- What somebody typed or chose stays with its record, and nothing goes over to another one. Doom knows a record by an `id`, or by what only it has: a
  link, a hidden field, the address of a form. So give the items of a list an `id`, `<tr id="order-{o.id}">`, or put a form with the id of the record
  into each. If only the place in the list tells them apart, typed text is not kept.
- With a time, text that somebody is typing stays, also if its record is gone meanwhile, until the form is sent. When the session is over the page
  leaves for the log-in, and what was typed is gone: nobody else may find it.
- `redirect("/?done=saved")` lets the next page say what happened. Write `data-once="done"` on the element that says it, and a reload does not say it again:
  the word is taken out of the address. On a page that is not live it stays there, so choose words that are still true later.
- A search form with `data-typing="true"` asks by itself when somebody stops typing for a moment.
- A message in `<output>` is read out. Your words for a form that did not work are in an element with the id `live-failed`, and those for one of which nobody
  knows, because the connection broke, in `live-lost`. Hide both with `hidden`. They then stand below the form.
- Links to other pages load them as always. So do the log-in and the question for the password before a route with [`fresh`](accounts.md#the-words):
  the visitor answers it, comes back to the page, and sends the form again. A page that only asks for itself does not leave for that question.

[`ui`](ui.md) does all of this by itself.

| Danger | What Doom does |
| --- | --- |
| A page with a script is a way in for other scripts | The browser gets the digest of one script of less than 10 KB, which is part of Doom, and runs nothing else: no script of the program, no `onclick`, no `eval`. Pages without `live` run none at all |
| The script puts a text of a visitor into the page as markup | It cannot make markup from a text. The browser reads the answer as a document in which nothing runs, and Trusted Types forbid the rest |
| Another site asks with the header of the script | The browser needs a permission first, and there is none. The checks for forged forms stay as they are |
| A page that nobody looks at keeps somebody signed in | What a page asks by itself does not count as a use of the session. When the session is over, the visitor sees the log-in |
| A field called `action` misleads the script | It never asks an element for its own properties |
| A list changes just when somebody presses a button | The press is ignored if something else came below the pointer |
| Somebody else signs in on the same computer | The page is loaded again, without what the one before typed |
| Two clicks send a form twice | The second is not sent while the first is on its way |

## Pictures and downloads

```
module shop
needs http.serve("8080"), fs.read("pictures/")

route GET "/" public => home
route GET "/pictures/{name}" public => picture

fn main() {}

fn home(req: Request) -> Html { return html("<img src=\"/pictures/tea.jpg\" alt=\"A cup of tea\">") }

fn picture(req: Request) -> Answer {
    let name = req.path["name"] ?? ""
    return file("pictures/{name}")
}
```

`file` sends a file from a folder that the module may read, and has all rules of `fs.read`: nothing leads out of the folder, and behind a
log-in the name has to use who is signed in. A person whose name has a `/` or `\` in it, or is `..`, gets no file (R037), and neither does
`ANN` where the folder is called `ann`. If people choose such names, call the folders by `hash(user)`. Give each person a folder: in one
folder that all share, `fs.list` shows the files of everybody, and a name such as `{user}-{title}` is refused for people with a `-` in
theirs.

The program does not see what is in the file. It cannot say what the file is either; the ending does:

| Endings | The browser |
| --- | --- |
| `png` `jpg` `jpeg` `gif` `webp` `avif` `ico` `mp3` `mp4` `webm` `woff2` | shows or plays it |
| `svg` `pdf` `txt` `csv` `json` `zip` | stores it, under the name of the file and not of the address. An `svg` in an `<img>` is still shown |

Any other ending, a missing file, a folder and a hidden file get status 404. So a page or a script never comes from a file, also if a
visitor was able to put one there. A file has at most 16 MiB, and the visitor 30 seconds to take it. Pages of Doom show pictures; a film,
a sound or a font is there for a link or another program, because the security headers let no page load one.

## Uploads

A route that says `upload` takes a form with files. Its handler gets them as its last parameter, by the names of their fields:

```
module gallery
needs http.serve("8080"), fs.write("pictures/")

route GET "/" public => home
route POST "/pictures" public upload => add

fn main() {}

fn home(req: Request) -> Html {
    return html("<form method=\"post\" action=\"/pictures\" enctype=\"multipart/form-data\"><input type=\"file\" name=\"photo\" accept=\"image/*\" aria-label=\"Picture\" required> <button>Send</button></form>")
}

fn add(req: Request, files: Map[Upload]) -> Answer {
    match files["photo"] {
        some(photo) => {
            let kind = upload.kind(photo)
            let id = id.new()
            if list.contains(["png", "jpg", "webp"], kind) && upload.save(photo, "pictures/{id}.{kind}") {
                return redirect("/")
            }
        }
        none => {}
    }
    return not_found(html("<p>Please choose a picture.</p>"))
}
```

| Function | Gives |
| --- | --- |
| `upload.kind(f)` | what the file is by its first bytes: `png`, `jpg`, `gif`, `webp`, `avif`, `ico`, `mp3`, `mp4`, `webm`, `woff2`, `pdf`, `zip`, or `""` |
| `upload.size(f)`, `upload.name(f)` | the number of bytes, and what the visitor calls the file |
| `upload.text(f)` | `Option[Str]`, for a CSV or another text |
| `upload.save(f, path)` | `true` if the file was stored, and `false` if there is one of this name already |

| Danger | What Doom does |
| --- | --- |
| A page or script comes in as a picture | The ending has to fit the first bytes. What the visitor says about the kind counts for nothing. A page, a script, an `svg` and a text are never stored by `upload.save` |
| `../../` in the name of a file | The path is that of `fs.write`: nothing leads out of the folder. Better still, never use the name; `id.new()` makes one |
| Somebody replaces the file of another person | A file that is there is never replaced, and behind a log-in the path has to use who is signed in |
| Many large files fill the memory | 16 MiB for a form, 20 parts, 10 seconds, and 128 MiB for all that arrive at the same time |
| A form that two programs read differently | 400, before your code runs |

Ordinary fields of the form are in `req.form` as always. A field in which nobody chose a file is not in the map. A field with several files is
refused, so leave out `multiple`; use several fields. If the request fails after `upload.save`, the file is removed again. On a public
route anyone can fill your disk in time: put uploads behind a log-in, or set `requests_per_minute`. A proxy in front of the server may have
a limit of its own that is lower than 16 MiB.

In a test, `upload.sample("a.png", "89504e470d0a1a0a")` makes a file from its name and its bytes in hex, so a test can call the handler.

## Calling other servers

Declare them first. A key goes only to the server it is declared for, and the program never holds it:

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

## Work without a visitor

```
module board
needs db, http.serve("8080"), log

struct Count { n: Int }

route GET "/" public => home
every "10m" => clean
daily "03:00" => report

fn main() { db.exec("CREATE TABLE IF NOT EXISTS notes (text TEXT, made INTEGER)") }

fn home(req: Request) -> Html { return html("<h1>Notes of the last hour</h1>") }

fn clean() {
    let hour_ago = time.now() - 3600000
    db.exec("DELETE FROM notes WHERE made < {hour_ago}")
}

fn report() {
    for row in db.query[Count]("SELECT count(*) AS n FROM notes") {
        log("{row.n} notes")
    }
}
```

`every` takes `s`, `m`, `h` or `d` and counts from the start of the server, at least `10s`. `daily` is a time in UTC. The function takes
nothing and gives nothing back. A job runs between the changes that visitors make, with a budget of its own. If it fails, its changes to
the database are undone, the log says why, and the next one runs as planned.

- A job that comes late runs once, however often its time has passed. While the server is not running, no job runs, and none is made up
  for. If something has to happen every day also with a server that is started often, use `daily` and not `every "1d"`.
- A job belongs to nobody, so it may read the records of everyone, as `main` may. Nothing it finds reaches a visitor by itself.
- A long job keeps the changes of visitors waiting, but not the pages.

## Many visitors at once

Pages are answered side by side, by as many workers as the computer has processors, at most 8. Everything that can change something
runs one after the other. So you never have to think about two changes at the same moment: read a number, add one and write it back,
and no other request comes in between. You do not mark anything for this. A `GET` route cannot change anything, and that is all Doom
needs to know.

- Give the program a file with `--db app.db`. A database in memory belongs to one worker, and then all requests wait for each other.
- Beside `app.db` there are `app.db-wal` and `app.db-shm` while the server runs, and after a crash. They belong to the database: copy it with
  `doom db backup copy.sqlite --db app.db`, and not only the one file.
- Each page sees one state of the database, also if somebody changes it meanwhile. After a change is answered, every later page shows it.
- A page that waits for another server, or takes long, keeps nobody waiting. A change that does so keeps the other changes waiting. A
  `POST` route that asks another server and changes nothing here says [`aside`](ai.md#in-a-server), and nobody waits for it.
- `--workers 1`, or `workers = 1` under `[limits]`, answers everything one after the other.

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

A restart signs everyone out, unless you give the server a file for the sessions:

```
doom run notes.doomed --db notes.db --sessions notes.sessions
```

Then people stay signed in, and whoever guesses passwords gets no new tries. A session does not last longer because of it. The file holds
digests, names and times, and nothing with which somebody could sign in. Doom makes it so that only you can read it, and refuses one that
others can read, that is broken, that another server uses, or that the program could reach. Delete it to sign everyone out.

[Running a program for others](running.md) shows how to ask whether a server is well, read its log, stop it without cutting anybody off,
and put it behind a proxy.

**To sign in from a script**, for instance to try a page, get `/login`, and send its hidden field `next` with `name` and `password` to `/login`, with a header
`Origin: http://localhost:8080`. The cookie that comes back is `Secure`. Browsers send such a cookie to `localhost` all the same, and other clients often do
not: in Python use `CookieJar(DefaultCookiePolicy(secure_protocols=("http", "https")))`.

## A log-in with a table of your own

If a program has people in a table already, it can keep them there. It names a function that finds the stored hash, and one that makes the page around the form:

```
module orders
needs db, http.serve("8080"), secrets("ANN_PASSWORD")

login "/login" => account, sign_in

route GET "/orders" login => list

migrate "001 accounts and orders" {
    db.exec("CREATE TABLE accounts (name TEXT PRIMARY KEY, hash TEXT NOT NULL)")
    db.exec("CREATE TABLE orders (id TEXT PRIMARY KEY, owner TEXT NOT NULL, item TEXT NOT NULL)")
}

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

fn main() {
    let hash = password.hash(secret("ANN_PASSWORD"))
    db.exec("INSERT OR REPLACE INTO accounts (name, hash) VALUES ('ann', {hash})")
}
```

Sessions, cookies and guesses are handled as above, and `fresh` works too. Second factors, links by e-mail and the pages below `/login` need `accounts`.
[`examples/notes.doom`](../examples/notes.doom) is a whole program of this kind, in which people join by themselves.

## What every answer has

A strict `Content-Security-Policy` without scripts, except for the one of Doom on a [live page](#pages-that-change-without-a-reload), `nosniff`,
`no-store` and the cross-origin headers. Requests that change something and come from another site get 403 before any code runs. Requests that two
readers could understand differently get
400. A request or a job that fails halfway changes nothing in the database, and a request leaves no file that it stored.

[SPEC.md](../SPEC.md) has all rules in section 14.3, those for calling other servers in 14.4, and those for live pages in 14.15.
