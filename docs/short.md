# Doom on one page

For coding agents, and people who know another language. `doom guide` has the rest.

Doom looks like Rust, without pointers, lifetimes, traits, macros, exceptions, null or `unsafe`. The compiler refuses programs with a known
security flaw. **An error is about the program, so change the program.** No comment, option or setting switches a rule off.

## The loop

`doom new shop --web` (or `--login`, `--api`, `--tool`) makes a package. Edit, then `doom check --json` until `ok` is true. It reports everything
at once: each finding has `line`, `code`, `message` and `fix`, `rules` has a wrong and a right program for each code, and `doom check --fix` makes
the repairs that have one right answer. A program that is stopped names file, line and calls; `doom run --trace` shows every step. Then `doom test`, `doom fmt`, and `doom review` for the person who decides.

## A program

```
module shelf
needs db, fs.read("data/")

struct Book { id: Id, title: Str, pages: Option[Int] }

fn add(title: Str) {
    let id = id.new()
    db.exec("INSERT INTO books (id, title) VALUES ({id}, {title})")
}

fn find(word: Str) -> List[Book] {
    let pattern = "%{word}%"
    return db.query[Book]("SELECT id, title, pages FROM books WHERE title LIKE {pattern}")
}

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS books (id TEXT PRIMARY KEY, title TEXT, pages INTEGER)")
    for line in text.lines(fs.read("data/books.txt")) {
        if text.trim(line) == "" { continue }
        add(text.trim(line))
    }
    let found = find(input("word"))
    for book in found {
        let pages = book.pages ?? 0
        print("{book.title}, {pages} pages")
    }
    let count = len(found)
    print("{count} found")
}
```

A file is a module: `module`, then `import` and `needs`, then `login`, `route`, jobs and `migrate`, then constants, types and functions. `main` takes nothing and
returns nothing. Input comes from `input("word")`, given as `--input word=tea`; one that is missing is `""`.

## Write this, not that

| Doom | Not |
| --- | --- |
| `let n = 0`, later `n = n + 1` | `let mut`, `n += 1`, `n++` |
| `"{name}"`, `"{book.title}"`: a hole holds a variable or a field; anything else gets a name first | `"{a + b}"`, `"{f(x)}"`, `"${name}"` (prints the `$`), `f"..."` |
| `"{{"` and `"}}"` for braces | `"\{"`, `'text'` |
| `\n`, `\t`, `\"`, `\\` and no other escape | `"\r"`, `"\u00e9"` |
| `"""` at the end of a line, the text below, `"""` at the start of the last line. Its indentation is taken off, and `"` needs no `\` | pages and SQL in one endless line |
| `for x in xs { }`, `for k, v in m { }`, `for i in list.range(0, n) { }`, `while n > 0 { }`, `break`, `continue` | `0..n`, `loop` |
| `[x.name for x in xs if x.open]` | `xs.map(...)`, `xs.filter(...)` |
| `maybe ?? 0`; `(maybe ?? 0) > 5` | `null`, `?.`, `unwrap()` |
| `let user = find(id) else { return missing() }`: the block leaves | `if let`, nested `match` |
| `match maybe { some(x) => f(x), none => 0 }` | `match` on numbers or texts |
| `let size = if n > 9 { "large" } else { "small" }` | `a ? b : c`, `else if` in a value |
| `const LIMIT = 100`, `const DAYS = ["Mon", "Tue"]` outside of functions | a constant as the template of `html` or SQL |
| `fn f(xs: List[Str], n: Int) -> Option[Int] { return none }` | `Vec<String>`, `&str`, `i64`, `<T>`, default arguments, closures |
| `return x` | a last expression without `return` |
| `xs = push(xs, x)`, `m = put(m, "key", x)`: a new value | `xs.push(x)`, `m["key"] = x` |
| `len(xs)`, `str(n)`, `text.trim(s)`: functions | methods such as `xs.len()`, `s.trim()` |
| `print("user: {name}")`: a line break from outside is written as `\n`; `print("Letter:\n{letter}")` keeps the lines of the letter | `print("Letter: {letter}")` for several lines |
| `u with { name: n }` for a changed copy | `u.name = n` |
| `Point { x: 1, y: 2 }` with every field | constructors, `impl`, classes |
| `// a comment` | `/* */`, `#` |

A name bound by `for` or `some(...)` must not be one that is already a variable there, and a function must not have the name of a built-in
such as `page`, `file`, `log` or `keys`. A line that begins with `(`, `[` or `-` continues the line before.

An enum is one of a few things. A `match` names every variant and has no `_`:

```
enum State { Open, Paid(Int) }

fn shown(state: State) -> Str { return match state { Open => "open", Paid(day) => "paid on {day}" } }
```

Make one with `State.Open` or `State.Paid(5)`. If no variant holds a value, there are `State.name(s)`, `State.parse(text)`, an Option, and the list
`State.all()`, for databases and forms.

## Types and functions

`Int` (64 bits; it stops the program instead of wrapping), `Bool`, `Str`, `Id`, `Html`, `Json`, `List[T]`, `Map[T]` with text keys, `Option[T]`, your
structs and enums. There are no floats: count cents. Nothing is converted by itself. An empty list, `map()` or `none` gets its type from later use, or
from a function with a result type. `/` and `%` round down, also below zero, so show an amount like this:

```
fn money(cents: Int) -> Str {
    let sign = if cents < 0 { "-" } else { "" }
    let size = if cents < 0 { -cents } else { cents }
    let whole = size / 100
    let rest = text.pad(str(size % 100), 2, "0")
    return "{sign}{whole}.{rest}"
}
```

| For | Functions |
| --- | --- |
| Values | `len(x)`, `str(x)`, `int(text)` (stops if it is no number), `xs[0]` (stops outside), `m["key"]` (an Option), `map()`, `put(m, k, v)`, `keys(m)`, `push(xs, x)` |
| Texts | `text.split(s, by)`, `lines(s)`, `join(list, between)`, `trim`, `lower`, `upper`, `contains(s, part)`, `starts_with`, `ends_with`, `replace(s, old, new)`, `slice(s, from, to)`, `find(s, part)` (Option), `count(s, part)`, `repeat(s, n)`, `pad(s, width, with)` on the left, `pad_end` on the right, `line(s)` for a line of a file: line breaks become `\n`, all with `text.` in front |
| Numbers in texts | `text.decimal("12.50", 2)` is `some(1250)`. It rounds what has more places, and gives `none` for what is no number. `text.decimal(s, 0)` reads a whole number |
| Lists | `list.range(from, to)`, `slice(xs, from, to)`, `sort(xs)` (of Int or Str), `reverse(xs)`, `unique(xs)`, `join(xs, ys)`, `contains(xs, x)`, `sum(xs)`, and as an Option `index(xs, x)`, `min(xs)`, `max(xs)`, all with `list.` |
| JSON | `json(value)` makes it. `json.read[T](s)` gives an Option of a struct `T` and ignores other fields. `json.parse[T](s)` stops at any difference |
| Records | `id.new()`, `id.parse(text)` (Option) |
| Secrets | `hmac(key, x)`, `secret.equals(a, b)`, `password.hash(p)`, `password.verify(p, some(hash))`, `random.bytes(32)`, `hash(x)` |
| Time | `time.now()`, milliseconds since 1970, in UTC. `time.text(ms)`, `time.day(ms)`, `time.format(ms, "DD MMM YYYY")` or `"d.M.YYYY"`, `time.parts(ms).year`, `time.add_months(ms, n)`; Options: `time.parse("2026-12-30")`, `time.of(year, month, day)` |

## What a module may do

It gets only what `needs` lists, and in a package only if `[grants]` in the `Doomfile` allows it.

| `needs` | Allows |
| --- | --- |
| `db` | `db.exec("...")`, `db.query[Row]("...")`: one SQLite database, given with `--db`. A `Row` has a field for each selected column, in this order |
| `fs.read("data/")`, `fs.write("out/")` | `fs.read(path)`, `fs.exists(path)`, `fs.list(folder)`, `fs.lines(path, from)` for large files, `fs.write(path, text)`, `fs.append(path, text)` below these folders, which have to be there |
| `net("https://api.example.com")` | `http.get(url)`, `http.post(url, body)`: a `Response` with `status: Int` and `body: Str`; `http.try_get`, `http.try_post`: the same as an Option |
| `net.key("https://api.example.com Authorization: Bearer <API_KEY>")` | adds a key to requests to this server, which the program never sees. It stands beside `net("https://api.example.com")`, and any header will do. `net.header` is for a header without a secret |
| `secrets("API_KEY")` | `secret("API_KEY")`, from the variable `DOOM_SECRET_API_KEY` |
| `exec("git")` | `exec("git", ["log", branch])`, without a shell |
| `http.serve("8080")` | routes |
| `mail("smtp.example.com")` | `mail.send(to, subject, body)`, signed in with the secrets `MAIL_USER` and `MAIL_PASSWORD` |
| `log` | `log(text)`, for the operator |

**The text of a statement, a page, a pattern, a program name or a server is one literal.** Never join it with `+`; put values into holes. In SQL a hole is
a bound value: `WHERE name = {name}`. It cannot be a column or a part of a quoted text, so join a `LIKE` pattern before. In `html("...")` each hole is
escaped for its place, also markup in a Str. So make a list of Html, `let items = [html("<li>{t}</li>") for t in texts]`, and write `<ul>{items}</ul>`.
In `required="{must}"`, `checked`, `hidden` and the like a Bool says whether the attribute is there; `none` leaves out any other. An address as a text
is `text.url("/orders/{id}")`.

Text from outside is untrusted. It may go into SQL, pages, files and output, but it may not choose a server or a program. `expect(x, "[a-z0-9-]+")` stops
the program if the text has another form, and the pattern has to name what it allows: no `.` and no `[^a]`. A path from outside is safe in `fs.read`: it
cannot leave the folder.

A secret is what `secret(...)` gives, and also an input or form field that is named like one, such as `password` or `token`. It goes nowhere, and no `if` may
depend on it or on its length. You may ask `password == ""`. Another name for the field only hides the problem.

## Web

```
module tasks
needs db, http.serve("8080"), mail("smtp.example.com")

login "/login" accounts second_factor mail "https://tasks.example.com" open => frame

route GET "/" login => home
route POST "/" login => add
route GET "/tasks/{id}" login => show

struct Task { id: Id, title: Str }

migrate "001 tasks" {
    db.exec("CREATE TABLE tasks (id TEXT PRIMARY KEY, owner TEXT NOT NULL, title TEXT NOT NULL)")
}

fn main() {}

fn frame(title: Str, body: Html) -> Html { return html("<title>{title}</title><h1>{title}</h1>{body}") }

fn home(req: Request, user: Str) -> Html {
    let tasks = db.query[Task]("SELECT id, title FROM tasks WHERE owner = {user}")
    let items = [html("<li><a href=\"/tasks/{t.id}\">{t.title}</a></li>") for t in tasks]
    return frame("Tasks", html("""
        <ul>{items}</ul>
        <form method="post" action="/"><input name="title" required> <button>Add</button></form>
        <a href="/login/account">Your account</a>
        """))
}

fn add(req: Request, user: Str) -> Answer {
    let title = text.trim(req.form["title"] ?? "")
    if title == "" { return redirect("/") }
    let id = id.new()
    db.exec("INSERT INTO tasks (id, owner, title) VALUES ({id}, {user}, {title})")
    return redirect("/")
}

fn show(req: Request, user: Str) -> Answer {
    let missing = not_found(html("<p>There is no such task.</p>"))
    let id = id.parse(req.path["id"] ?? "") else { return missing }
    for task in db.query[Task]("SELECT id, title FROM tasks WHERE id = {id} AND owner = {user}") {
        return page(frame(task.title, html("<a href=\"/\">Back</a>")))
    }
    return missing
}
```

`main` runs first, then the server starts. Each `migrate` runs once per database before that, and holds only literal `db.exec`. Never change one that ran; write another below. Every route says `public`, `login` or `guard(f)`, where `f(req: Request) -> Option[Str]` finds who calls, for
instance from a token in `req.headers["authorization"]`. `Request` has `path`, `query`, `form` and `headers`, all `Map[Str]`, and `body: Str`. A handler
gives `Html`, `Json`, or an `Answer`: `page(html)`, `redirect("/orders/{id}")`, `not_found(html)`, `file("pictures/{name}")`.

- Behind `login` or a guard, a statement that uses the request also uses `{user}`. `login shared` says that all who are signed in see the same records; leave it out where one belongs to one person.
- A GET route changes nothing. Send a form with `method="post"`, and answer with `redirect`.
- **Doom keeps the accounts,** without a table, a hash or a page of yours. With `mail` and `open` people join and choose passwords with a link by e-mail, and
  `user` is their address. Without `mail` write `login "/login" accounts => frame`, and `account.create(name, password)` makes one, with at least 15
  characters. `account.remove(user)` ends one. A table of your own is possible too: `doom guide web`.
- A request that stops answers with an error page, changes nothing, and the server goes on.
- `route POST "/delete" login fresh "5m" => delete` asks for the password again.
- `mail.send(user, "Subject", text)` is a Bool. A visitor never picks who gets a mail. Data of a person goes to others only with `personal.share(text)`.
  `--mail-folder mail` writes files instead.
- There is no JavaScript in pages, no `onclick` and no `style` attribute. `live` at the end of a route, `route GET "/" login live => home`,
  changes the page without a reload. Write it on the POST routes of its forms too, and `live "10s"` for a page that also asks for itself.
- For whole pages run `doom add ui`, then `import ui`: `ui.view(ui.site("Shop"), "Orders", [ui.table(head, rows)])`, forms that check what comes back,
  charts, and `ui.door(site, title, form)` for the accounts. `doom guide ui` has every function with its code.
- For files write `route POST "/" login upload => add`, `enctype="multipart/form-data"` in the form, and `files: Map[Upload]` as the last parameter. Then
  `files["photo"]` is an Option, `upload.kind(f)` says what the file is, such as `png`, and `upload.save(f, "pictures/{id}.{kind}")` answers whether it was stored.
- Work without a visitor stands beside the routes: `every "10m" => clean` (`s`, `m`, `h`, `d`, at least `10s`) or `daily "03:00" => report` (UTC), with
  `fn clean() { ... }`, which takes and returns nothing. If it stops, its changes are undone, and the next one runs as planned.
- Changes run one after the other and pages side by side, so there is nothing to lock.
- Run it with `doom run app.doomed --db app.db --sessions app.sessions`. Without the first file the data is gone after a restart, and without the
  second one everybody is signed out.
- A program that calls with POST, PUT, PATCH or DELETE sends an `Origin` header with the address of the server.
- JSON: `route POST "/api/tasks" guard(who) json => add` with `fn add(req: Request, user: Str, task: NewTask) -> Answer`. What does not fit the struct gets 400.
  `json.answer(201, x)` gives a status: 200, 201, 202, 400, 403, 404, 409, 410 or 422.
- AI agents: `tools "/mcp"`, and below a line `/// What it does.`, `tool find guard(who) reads => find`. The parameters after `user: Str` are the arguments, and `reads`
  says that it changes nothing. `///` describes routes, structs and fields too, and `doom api` makes OpenAPI of it.
- What asks a slow server such as an AI model and changes nothing here: `route POST "/ask" login aside => ask`, `tool ask guard(who) aside => ask`. Nobody waits for it.
  Store the answer with a second POST. A GET and `reads` cannot send a POST to others.
- AI models: `doom add ai --grant`, and `doom guide ai`. `json.schema[T]()` describes a struct for a model. Text about a signed-in person needs `personal.share` here too.

## Data of others

```
module rates
needs net("https://api.example.com")

struct Rate { currency: Str, rate: Str }

fn main() {
    let cents = rate(input("currency")) else {
        print("no rate today")
        return
    }
    print("one euro is {cents} cents")
}

fn rate(currency: Str) -> Option[Int] {
    let answer = http.try_get("https://api.example.com/rates/{currency}?base=EUR") else { return none }
    let found = json.read[Rate](answer.body) else { return none }
    return text.decimal(found.rate, 2)
}
```

A field that may be missing is an `Option`. A number with a fraction is read into a `Str`.

## Contracts

```
struct Item { name: Str, cents: Int }
    keeps cents > 0 && cents <= 1000000

fn change(items: List[Item], paid: Int) -> Int
    requires paid >= 0
    ensures result <= paid
{
    let left = paid
    for i in items
        invariant left <= paid
    {
        left = left - i.cents
    }
    return left
}
```

Write `requires` for what a caller must ensure and `ensures` for what it may rely on. `keeps` holds for every value of a
struct, `invariant` before and after each round (`done` counts them in a `for`), `check x > 0` where it stands, and `decreases n` below a `while` shows that
it ends. For lists there are `all x in xs: x > 0` and `any x in xs: x > 0`. They only look at values: no `db`, `print` or `input`. The machine checks all of them, and
a broken one stops the program (R042, R043). So test what visitors type with `if`.

`doom prove --json` says why something is only `checked`, with an `example` and a line to `suggest`. If the example can happen, change the code. Never weaken a
contract, or add a `requires` that the task does not state.

## Tests

`src/main_test.doom` begins with `module main_test` and `import main`, calls `pub` functions as `main.name(...)`, and has no `main`:

```
module sum_test

fn sum(a: Int, b: Int) -> Int { return a + b }

fn test_two_numbers() -> Bool { return sum(1, 2) == 3 }

fn test_order_does_not_matter(a: Int, b: Int) -> Bool
    requires a > 0 && a < 1000 && b > 0 && b < 1000
{
    return sum(a, b) == sum(b, a)
}

fn r001_too_large_stops() { sum(9223372036854775807, 1) }
```

A test with parameters runs with a hundred values. `r021_...` passes if Doom stops it with R021. The database and the folders are new for each test,
and `input("abc")` is the text `abc`. A password in a test is `input("a long password")`. `f(int(input("11")))` breaks a contract on purpose; `f(11)` does not build. Build a
request like this, with `map()` for what is empty: `Request { method: "POST", path: map(), query: map(), form: put(map(), "title", "x"), headers: map(),
body: "" }`. `doom check` leaves tests out. `[grants]` hold in them too, so test functions that take the text of a file. `answer.status` and `answer.body` show what a handler answered. `str(html)` gives the text of a page for `text.contains`.

## A package

```
[package]
name = "shop"
version = "0.1.0"
entry = "src/main.doom"

[grants]
db = true
"http.serve" = ["8080"]
```

`import util` means `util.doom` beside the entry. It shares what is marked `pub`, as `util.clean(x)` and `util.Row`, and what it takes with `pub import`.
Each module has its own `needs`; the routes stand in the entry. `[grants]` belongs to a person. If a feature needs more, ask: which module, what for, and
what could go wrong.

## What the common errors want

| Code | Do this |
| --- | --- |
| B001 | Read the message: a form from another language. See the table above |
| B010, B011 | Add the smallest capability to `needs` of this module. If the Doomfile refuses it, ask a person |
| B013 | Remove what nothing uses, or write the code that uses it |
| B020, B021 | One literal text, with values in holes |
| B030, B036 | Keep the secret out. Compare with `secret.equals`, store `hmac` or `password.hash`, send keys with `net.key` |
| B041 | A call that gives a Bool needs an `if` |
| B033 | `secret("NAME")` instead of the key. If it is harmless, another name for the variable |
| B035 | `AND owner = {user}` in the statement, with the name as it is: not changed, calculated with, read back from JSON, joined with nothing between (`"{user}{x}"`; `"{user}:{x}"` is fine), or something else on one side of an `if` |
| B042 | `id TEXT PRIMARY KEY`, `id.new()`, and the type `Id` |
| B043 | The call breaks a contract. Correct the call |
| B045 | Leave the person out of the question to the model, or ask the owner of the program before you write `personal.share` |
| B046 | The SQL does not fit the tables. Correct the name, or add a `migrate` |
