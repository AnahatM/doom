# Cookbook

Short programs to copy, each for one task. Each one is complete and compiles as it stands. Save it as `app.doom`, then:

```
doom build app.doom
doom run app.doomed
```

| Recipe | Shows |
| --- | --- |
| [Read a JSON file](#read-a-json-file) | `fs.read`, `json.parse` |
| [Store records and find them](#store-records-and-find-them) | `db`, `Id` |
| [Check input before you use it](#check-input-before-you-use-it) | `expect`, `int` |
| [A page with a form](#a-page-with-a-form) | routes, `redirect` |
| [Show pictures from a folder](#show-pictures-from-a-folder) | `file` |
| [Accounts and private records](#accounts-and-private-records) | `accounts`, records of one person |
| [Reminders by e-mail](#reminders-by-e-mail) | `accounts`, `mail.send`, `daily` |
| [An album with uploads](#an-album-with-uploads) | `upload`, `upload.save`, `file` |
| [An invoice with dates](#an-invoice-with-dates) | `time.parse`, `time.format`, `time.add_months`, `text.pad` |
| [Read a large log](#read-a-large-log) | `fs.lines`, `map` |
| [Call an API with a key](#call-an-api-with-a-key) | `net`, `net.key`, `http.get` |
| [Read an API that may be down](#read-an-api-that-may-be-down) | `http.try_get`, `json.read`, `text.decimal` |
| [Take JSON from other programs](#take-json-from-other-programs) | `route ... json`, `json.answer`, `///` |
| [A tool for AI agents](#a-tool-for-ai-agents) | `tools`, `tool`, `reads` |
| [Sort letters with an AI model](#sort-letters-with-an-ai-model) | `doom add ai`, `json.schema`, `enum` |
| [Receive a signed webhook](#receive-a-signed-webhook) | `hmac`, `json.parse` |
| [Test a module](#test-a-module) | `doom test` |
| [Give a program more, or less](#give-a-program-more-or-less) | limits |

## Read a JSON file

The type says what the file has to look like. A missing field, an unknown one or a text in the place of a number stops the
program with R040, so nothing half-read goes further.

```
module stock
needs fs.read("data/")

struct Item { name: Str, count: Int, note: Option[Str] }

fn main() {
    for item in json.parse[List[Item]](fs.read("data/stock.json")) {
        let note = match item.note { some(text) => " ({text})", none => "" }
        print("{item.name}: {item.count}{note}")
    }
}
```

With this in `data/stock.json`, it prints `tea: 3` and `jam: 0 (more on Monday)`:

```json
[{ "name": "tea", "count": 3, "note": null }, { "name": "jam", "count": 0, "note": "more on Monday" }]
```

## Store records and find them

Values go into the statement in braces. The compiler binds them, so quotes in a value stay what they are. `id.new()` makes a
reference that nobody can guess. A table that counts its rows does not compile.

```
module contacts
needs db

struct Contact { id: Id, name: Str, city: Option[Str] }

fn add(name: Str, city: Option[Str]) {
    let id = id.new()
    db.exec("INSERT INTO contacts (id, name) VALUES ({id}, {name})")
    match city {
        some(place) => { db.exec("UPDATE contacts SET city = {place} WHERE id = {id}") }
        none => {}
    }
}

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS contacts (id TEXT PRIMARY KEY, name TEXT, city TEXT)")
    add("Ann O'Neill", some("Cork"))
    add("Bob", none)

    let part = input("name")
    for contact in db.query[Contact]("SELECT id, name, city FROM contacts WHERE instr(name, {part}) > 0 ORDER BY name") {
        let city = contact.city ?? "no city"
        print("{contact.name}, {city}")
    }
}
```

`doom run app.doomed --db contacts.db --input name=Ann` keeps the records in a file. Without `--db` they are gone afterwards.

## Check input before you use it

`expect` stops the program if a text does not have the form you ask for, and `int` if it is no whole number. The pattern has to
say which characters it allows: `.*` does not compile.

```
module invoice
needs fs.read("invoices/")

fn main() {
    let customer = expect(input("customer"), "[a-z][a-z0-9-]*")
    let year = int(input("year"))
    if year < 2000 || year > 2100 {
        print("The year has to be between 2000 and 2100.")
        return
    }
    print(fs.read("invoices/{customer}/{year}.txt"))
}
```

`--input customer=../../etc` ends with `DOOMED[R040]`. Without `expect` it would end with `DOOMED[R021]`, because a path never leaves
the folder that `needs` names.

## A page with a form

A GET route cannot change anything, so the form is sent with POST. `redirect` keeps a reload from sending it again. Forms that
another web site sends are refused before your code runs.

```
module wishes
needs db, http.serve("8080")

route GET "/" public => list
route POST "/" public => add

struct Wish { text: Str }

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS wishes (text TEXT)")
}

const LONGEST = 200

fn list(req: Request) -> Html {
    let wishes = db.query[Wish]("SELECT text FROM wishes ORDER BY rowid DESC LIMIT 100")
    let items = [html("<li>{wish.text}</li>") for wish in wishes]
    return html("""
        <!DOCTYPE html>
        <html lang="en">
        <head><title>Wishes</title></head>
        <body>
        <h1>Wishes</h1>
        <form method="post" action="/">
            <label>Your wish <input name="text" required maxlength="{LONGEST}"></label>
            <button>Add</button>
        </form>
        <ul>{items}</ul>
        </body>
        </html>
        """)
}

fn add(req: Request) -> Answer {
    let text = req.form["text"] ?? ""
    // The browser checks too, but anyone can send a request without one.
    if text != "" && len(text) <= LONGEST {
        db.exec("INSERT INTO wishes VALUES ({text})")
    }
    return redirect("/")
}
```

Open <http://localhost:8080/>.

## Show pictures from a folder

```
module gallery
needs http.serve("8080"), fs.read("pictures/")

route GET "/" public => home
route GET "/pictures/{name}" public => picture

fn main() {}

fn home(req: Request) -> Html {
    let pictures = [html("<img src=\"/pictures/{name}\" alt=\"\">") for name in ["green.jpg", "black.jpg"]]
    return html("<h1>Tea</h1>{pictures}")
}

fn picture(req: Request) -> Answer {
    let name = req.path["name"] ?? ""
    return file("pictures/{name}")
}
```

`file` sends pictures, films, documents and archives by the ending of their names, and answers 404 if there is no such file. Whatever a
visitor writes into the address, nothing outside of `pictures/` is sent. For downloads of the person who is signed in, use the name of the
person as the folder: `file("invoices/{user}/{name}")`. A name that would lead to the folder of somebody else is refused.

## Accounts and private records

Doom keeps the names and passwords, makes the pages for them, and slows down guesses. Take `owner = {user}` out of the query, and the program does
not compile any more.

```
module diary
needs db, http.serve("8080")

login "/login" accounts => frame

route GET "/" login => mine
route POST "/" login => write

struct Entry { text: Str }

migrate "001 entries" { db.exec("CREATE TABLE entries (owner TEXT NOT NULL, text TEXT NOT NULL)") }

fn main() { account.create(input("name"), input("password")) }

fn frame(title: Str, form: Html) -> Html { return html("<title>{title}</title><h1>{title}</h1>{form}") }

fn mine(req: Request, user: Str) -> Html {
    let entries = db.query[Entry]("SELECT text FROM entries WHERE owner = {user}")
    let items = [html("<li>{entry.text}</li>") for entry in entries]
    return frame("Diary of {user}", html("""
        <ul>{items}</ul>
        <form method="post" action="/">
            <input name="text" aria-label="New entry" required>
            <button>Write</button>
        </form>
        <p><a href="/login/account">Your account</a></p>
        """))
}

fn write(req: Request, user: Str) -> Answer {
    let text = req.form["text"] ?? ""
    db.exec("INSERT INTO entries (owner, text) VALUES ({user}, {text})")
    return redirect("/")
}
```

`doom run app.doomed --db diary.db --input name=ann --input "password=tea with a little milk"` makes the first account. A password has at least 15
characters. To let people join by themselves, take the next recipe.

## Reminders by e-mail

People join with their address, and every morning they get what they wrote down for this day. Doom keeps the accounts and has all pages
for them. A job sends the mail: addresses from the database pass `expect` first, because text from outside never chooses who gets a mail.

```
module reminders
needs db, http.serve("8080"), mail("smtp.example.com"), log

login "/login" accounts second_factor mail "https://reminders.example.com" open => frame

route GET "/" login => home
route POST "/" login => add
daily "06:00" => remind

migrate "001 reminders" {
    db.exec("CREATE TABLE reminders (owner TEXT NOT NULL, day TEXT NOT NULL, text TEXT NOT NULL)")
}

struct Reminder { owner: Str, text: Str }

fn main() {}

fn frame(title: Str, form: Html) -> Html {
    return html("<title>{title}</title><h1>{title}</h1>{form}")
}

fn home(req: Request, user: Str) -> Html {
    return frame("Remind me", html("""
        <form method="post" action="/">
            <p><label>On <input name="day" type="date" required></label></p>
            <p><label>Of <input name="text" required></label></p>
            <p><button>Remember</button></p>
        </form>
        <p><a href="/login/account">Your account</a></p>
        """))
}

fn add(req: Request, user: Str) -> Answer {
    let day = req.form["day"] ?? ""
    let text = req.form["text"] ?? ""
    db.exec("INSERT INTO reminders (owner, day, text) VALUES ({user}, {day}, {text})")
    return redirect("/")
}

fn remind() {
    let today = time.day(time.now())
    for r in db.query[Reminder]("SELECT owner, text FROM reminders WHERE day = {today}") {
        let to = expect(r.owner, "[a-z0-9.@_+-]+")
        if !mail.send(to, "For today", r.text) { log("one reminder too many") }
    }
}
```

Try it with `doom run app.doomed --db app.db --mail-folder mail`, which writes each mail into a file. [Accounts and e-mail](accounts.md) says
what a real mail server needs.

## An album with uploads

Each person sends pictures and sees only their own. The route says `upload`, and the form `enctype="multipart/form-data"`. The program picks
the name, and `upload.save` looks at the first bytes, so a page that calls itself `cat.png` is never stored.

```
module album
needs db, http.serve("8080"), fs.read("pictures/"), fs.write("pictures/")

login "/login" accounts => frame

route GET "/" login => mine
route POST "/" login upload => add
route GET "/pictures/{id}" login => show

struct Picture { id: Id, kind: Str, title: Str }

migrate "001 pictures" {
    db.exec("CREATE TABLE pictures (id TEXT PRIMARY KEY, owner TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL)")
}

fn main() { account.create(input("name"), input("password")) }

fn frame(title: Str, form: Html) -> Html { return html("<title>{title}</title><h1>{title}</h1>{form}") }

fn mine(req: Request, user: Str) -> Html {
    let found = db.query[Picture]("SELECT id, kind, title FROM pictures WHERE owner = {user} ORDER BY title")
    let pictures = [html("<li><img src=\"/pictures/{p.id}\" alt=\"{p.title}\" width=\"300\"></li>") for p in found]
    return html("""
        <h1>Pictures of {user}</h1>
        <ul>{pictures}</ul>
        <form method="post" action="/" enctype="multipart/form-data">
            <label>Title <input name="title" required maxlength="100"></label>
            <label>Picture <input type="file" name="photo" accept="image/*" required></label>
            <button>Send</button>
        </form>
        """)
}

fn add(req: Request, user: Str, files: Map[Upload]) -> Answer {
    let photo = files["photo"] else { return problem() }
    let title = req.form["title"] ?? ""
    let id = id.new()
    let kind = upload.kind(photo)
    if !list.contains(["png", "jpg", "gif", "webp"], kind) { return problem() }
    // The same for one person, and never the beginning of the name of another.
    let owner = hash(user)
    if !upload.save(photo, "pictures/{owner}-{id}.{kind}") { return problem() }
    db.exec("INSERT INTO pictures VALUES ({id}, {user}, {kind}, {title})")
    return redirect("/")
}

fn problem() -> Answer {
    return page(html("<p>Please choose a PNG, JPEG, GIF or WebP picture.</p><p><a href=\"/\">Back</a></p>"))
}

fn show(req: Request, user: Str) -> Answer {
    let missing = not_found(html("<p>There is no such picture.</p>"))
    let id = id.parse(req.path["id"] ?? "") else { return missing }
    let owner = hash(user)
    for p in db.query[Picture]("SELECT id, kind, title FROM pictures WHERE id = {id} AND owner = {user}") {
        return file("pictures/{owner}-{p.id}.{p.kind}")
    }
    return missing
}
```

Make the folder `pictures` first, and start it with `--db album.db --input name=ann --input "password=..."`, as the diary above. If the statement
after `upload.save` fails, the picture is removed again, so files and records stay together.

## An invoice with dates

`time.parse` reads the day, and `none` stands for one that does not exist. One month after January 31 is the last day of February.
Amounts are counted in cents.

```
module invoice

struct Line { what: Str, cents: Int }

fn euros(cents: Int) -> Str {
    let whole = cents / 100
    let rest = text.pad(str(cents % 100), 2, "0")
    return text.pad("{whole}.{rest}", 10, " ")
}

fn main() {
    let day = time.parse(input("day")) ?? time.now()
    let number = time.format(day, "YYYYMMDD")
    let issued = time.format(day, "DD MMM YYYY")
    print("Invoice {number} of {issued}")
    let lines = [Line { what: "Tea for two", cents: 780 }, Line { what: "Cake", cents: 1205 }]
    for line in lines {
        let amount = euros(line.cents)
        print("{amount}  {line.what}")
    }
    let total = euros(list.sum([line.cents for line in lines]))
    let due = time.format(time.add_months(day, 1), "DD MMM YYYY")
    print("{total}  to be paid by {due}")
}
```

`--input day=2027-01-31` prints:

```text
Invoice 20270131 of 31 Jan 2027
      7.80  Tea for two
     12.05  Cake
     19.85  to be paid by 28 Feb 2027
```

## Read a large log

`fs.read` stops at 1,000,000 characters. `fs.lines` gives at most 10,000 lines at once, from a file of up to 1 GiB, and goes on where it was. The
end is an empty list. This program counts the errors of each day, in lines such as `2026-12-30T14:05:09Z ERROR disk full`.

```
module errors
needs fs.read("logs/")

fn main() {
    let days = map()
    let from = 0
    let lines = fs.lines("logs/server.log", from)
    while len(lines) > 0 {
        for line in lines {
            if !text.contains(line, " ERROR ") { continue }
            let day = text.slice(line, 0, 10)
            days = put(days, day, (days[day] ?? 0) + 1)
        }
        from = from + len(lines)
        lines = fs.lines("logs/server.log", from)
    }
    for day, count in days { print("{day}: {count}") }
}
```

Each line costs a few steps, so a million lines need a larger budget: `doom run app.doomed --fuel 50000000`. To write a log, put each value on
one line, or a visitor adds lines of their own: `let who = text.line(name)` and `fs.append("logs/server.log", "{day} {who}\n")`.

## Call an API with a key

`net.key` tells the runtime to add the key to requests to this one server. The program never holds the key, so it cannot leak it.

```
module weather
needs net("https://api.example.com"), net.key("https://api.example.com Authorization: Bearer <WEATHER_KEY>")

struct Weather { city: Str, degrees: Int }

fn main() {
    let city = input("city")
    let answer = http.get("https://api.example.com/v1/weather/{city}?unit=celsius")
    if answer.status != 200 {
        print("The weather service answered with {answer.status}.")
        return
    }
    let weather = json.parse[Weather](answer.body)
    print("{weather.city}: {weather.degrees} degrees")
}
```

Provide the key as `DOOM_SECRET_WEATHER_KEY`. `{city}` becomes one encoded piece of the address, whatever it contains.

## Read an API that may be down

Name only the fields you need; `json.read` ignores the others. A decimal number goes into a `Str`, and `text.decimal` makes a whole
number of its smallest units from it. Every step that can fail gives an `Option`, so the program goes on whatever the server does.

```
module forecast
needs net("https://api.example.com")

struct Now { temperature: Str, wind: Option[Str] }
struct Forecast { city: Str, now: Now }

fn load(city: Str) -> Option[Forecast] {
    let answer = http.try_get("https://api.example.com/v1/forecast?city={city}") else { return none }
    return if answer.status == 200 { json.read[Forecast](answer.body) } else { none }
}

fn tenths(number: Str) -> Str {
    let n = text.decimal(number, 1) else { return "?" }
    let sign = if n < 0 { "-" } else { "" }
    let size = if n < 0 { -n } else { n }
    let whole = size / 10
    let rest = size % 10
    return "{sign}{whole}.{rest}"
}

fn main() {
    for city in ["Oslo", "Turin"] {
        let forecast = load(city) else {
            print("{city}: no forecast right now")
            continue
        }
        let degrees = tenths(forecast.now.temperature)
        let wind = match forecast.now.wind { some(speed) => tenths(speed), none => "unknown" }
        print("{city}: {degrees} degrees, wind {wind}")
    }
}
```

This answer gives `Oslo: -3.5 degrees, wind unknown`:

```json
{ "id": 77.25, "city": "Oslo", "now": { "temperature": -3.46, "humidity": 0.81 }, "source": { "station": "18700" } }
```

If the server is down, sends an error page or changes the form of its data, the line says `no forecast right now`.

## Take JSON from other programs

The type of the last parameter says what the JSON has to be. What does not fit is answered with status 400 and the name of the field, before `add` runs.

```
module votes
needs db, http.serve("8080")

/// Counts a vote.
route POST "/votes" public json => add
/// The result so far.
route GET "/votes" public => show

/// One vote.
struct Vote {
    /// The number of the answer, from 1 to 3.
    choice: Int,
    reason: Option[Str]
}
struct Count { choice: Int, votes: Int }
struct Problem { error: Str }

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS votes (choice INTEGER, reason TEXT)")
}

fn add(req: Request, vote: Vote) -> Answer {
    if vote.choice < 1 || vote.choice > 3 {
        return json.answer(422, Problem { error: "there are the choices 1, 2 and 3" })
    }
    let reason = vote.reason ?? ""
    db.exec("INSERT INTO votes (choice, reason) VALUES ({vote.choice}, {reason})")
    return json.answer(201, vote)
}

fn show(req: Request) -> Json {
    return json(db.query[Count]("SELECT choice, count(*) FROM votes GROUP BY choice"))
}
```

```
curl http://localhost:8080/votes -H "Origin: http://localhost:8080" -H "Content-Type: application/json" -d '{"choice": 2}'
```

`doom api app.doom` describes both routes for other programs. [More about JSON](api.md).

## A tool for AI agents

An agent finds the function at `http://localhost:8080/mcp`, reads the lines that begin with `///`, and calls it. It is open to everybody here, because
opening times are no secret. [Tools with a token](api.md#tools-for-agents) are for everything else.

```
module shop
needs http.serve("8080")

tools "/mcp"

/// Says when the shop is open on a day. Ask before you promise a visit.
tool opening_times public reads => times

fn times(
    /// A day such as 2026-12-30.
    day: Str
) -> Str {
    let moment = time.parse(day) else { return "This is no day. Write it like 2026-12-30." }
    let weekday = time.parts(moment).weekday
    if weekday == 7 { return "closed" }
    return if weekday == 6 { "10:00 to 14:00" } else { "9:00 to 18:00" }
}

fn main() {}
```

## Sort letters with an AI model

`doom add ai --grant` puts the module `ai` into the package first. The model gets the letter and a type for its answer. What comes back is read as
text from outside: a kind that the program does not know is sorted by a person, whatever the letter told the model.

~~~doom
module letters
import ai
needs db

const MODEL = "claude-opus-5-6"
const TASK = "Say what kind of letter this is: Order, Complaint or Other."

enum Kind { Order, Complaint, Other }
struct Sorted { kind: Str }
struct Letter { id: Id, text: Str }

fn kind(letter: Str) -> Kind {
    let answer = ai.fill(MODEL, 500, TASK, letter, json.schema[Sorted]()) else { return Kind.Other }
    let sorted = json.read[Sorted](answer) else { return Kind.Other }
    return Kind.parse(sorted.kind) ?? Kind.Other
}

fn main() {
    for letter in db.query[Letter]("SELECT id, text FROM letters WHERE kind IS NULL LIMIT 20") {
        let found = Kind.name(kind(letter.text))
        db.exec("UPDATE letters SET kind = {found} WHERE id = {letter.id}")
    }
}
~~~

[Asking AI models](ai.md) says what a letter can and cannot talk the program into.

## Receive a signed webhook

The sender signs each message with a key that both sides know. Compare the signature before you read the message.

```
module payments
needs db, http.serve("8080"), secrets("WEBHOOK_KEY"), log

route POST "/payments" public => receive

struct Payment { order: Str, cents: Int }

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS payments (order_name TEXT PRIMARY KEY, cents INTEGER)")
}

fn receive(req: Request) -> Answer {
    let given = req.headers["x-signature"] ?? ""
    if given != hmac(secret("WEBHOOK_KEY"), req.body) {
        log("a payment had a wrong signature")
        return not_found(html("<p>Nothing here.</p>"))
    }
    let payment = json.parse[Payment](req.body)
    // The same message may arrive twice, and counts once.
    db.exec("INSERT OR IGNORE INTO payments VALUES ({payment.order}, {payment.cents})")
    return page(html("<p>Thank you.</p>"))
}
```

## Test a module

`price.doom`:

```
module price

pub fn with_tax(cents: Int, percent: Int) -> Int {
    return cents + cents * percent / 100
}
```

`price_test.doom` beside it. A test answers `true`, or is stopped with the code in its name:

```
module price_test
import price

fn test_tax_is_added() -> Bool { return price.with_tax(1000, 20) == 1200 }

fn r001_a_price_that_is_too_large() { price.with_tax(9223372036854775807, 20) }
```

`doom test price_test.doom` runs both. Tests get an empty database and an empty folder, and cannot reach the network or start programs.

## Give a program more, or less

A program may use 2,000,000 steps, and a server as many again for each request. This one needs more:

```
module sum

fn main() {
    let total = 0
    let n = 1
    while n <= 500000 {
        total = total + n
        n = n + 1
    }
    print(total)
}
```

`doom run app.doomed` stops with `DOOMED[R010]`, and `doom run app.doomed --fuel 20000000` prints `125000250000`. In a package the
`Doomfile` sets the limit, and `--fuel` can only lower it:

```toml
[limits]
fuel = 20000000
```

[Performance](performance.md#limits) lists the limits that are fixed.
