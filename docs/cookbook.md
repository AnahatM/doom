# Cookbook

Short programs to copy. Each one is complete and compiles as it stands. Save it as `app.doom`, then:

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
| [Accounts and private records](#accounts-and-private-records) | `login`, records of one person |
| [Call an API with a key](#call-an-api-with-a-key) | `net`, `net.key`, `http.get` |
| [Read an API that may be down](#read-an-api-that-may-be-down) | `http.try_get`, `json.read`, `text.decimal` |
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
        let name = item.name
        let count = item.count
        let note = match item.note { some(text) => " ({text})", none => "" }
        print("{name}: {count}{note}")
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
        let name = contact.name
        let city = match contact.city { some(place) => place, none => "no city" }
        print("{name}, {city}")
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

fn list(req: Request) -> Html {
    let items = html("")
    for wish in db.query[Wish]("SELECT text FROM wishes ORDER BY rowid DESC LIMIT 100") {
        let text = wish.text
        items = html("{items}<li>{text}</li>")
    }
    return html("<!DOCTYPE html><html lang=\"en\"><head><title>Wishes</title></head><body><h1>Wishes</h1><form method=\"post\" action=\"/\"><label>Your wish <input name=\"text\" required maxlength=\"200\"></label> <button>Add</button></form><ul>{items}</ul></body></html>")
}

fn add(req: Request) -> Answer {
    let text = match req.form["text"] { some(given) => given, none => "" }
    // The browser checks too, but anyone can send a request without one.
    if text != "" && len(text) <= 200 {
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
    let page = html("<h1>Tea</h1>")
    for name in ["green.jpg", "black.jpg"] { page = html("{page}<img src=\"/pictures/{name}\" alt=\"\">") }
    return page
}

fn picture(req: Request) -> Answer {
    let name = match req.path["name"] { some(n) => n, none => "" }
    return file("pictures/{name}")
}
```

`file` sends pictures, films, documents and archives by the ending of their names, and answers 404 if there is no such file. Whatever a
visitor writes into the address, nothing outside of `pictures/` is sent. For downloads of the person who is signed in, use the name of the
person as the folder: `file("invoices/{user}/{name}")`.

## Accounts and private records

You say where the password hash of a person is. Doom makes the form, checks the password, keeps the session and slows down
guesses. Take `owner = {user}` out of the query, and the program does not compile any more.

```
module diary
needs db, http.serve("8080"), secrets("ANN_PASSWORD")

login "/login" => account, sign_in

route GET "/" login => mine
route POST "/" login => write

struct Account { hash: Str }
struct Entry { text: Str }

fn main() {
    db.exec("CREATE TABLE accounts (name TEXT PRIMARY KEY, hash TEXT)")
    db.exec("CREATE TABLE entries (owner TEXT, text TEXT)")
    let hash = password.hash(secret("ANN_PASSWORD"))
    db.exec("INSERT INTO accounts VALUES ('ann', {hash})")
}

fn account(name: Str) -> Option[Str] {
    for found in db.query[Account]("SELECT hash FROM accounts WHERE name = {name}") { return some(found.hash) }
    return none
}

fn sign_in(form: Html) -> Html { return html("<h1>Sign in</h1>{form}") }

fn mine(req: Request, user: Str) -> Html {
    let items = html("")
    for entry in db.query[Entry]("SELECT text FROM entries WHERE owner = {user}") {
        let text = entry.text
        items = html("{items}<li>{text}</li>")
    }
    return html("<h1>Diary of {user}</h1><ul>{items}</ul><form method=\"post\" action=\"/\"><input name=\"text\" aria-label=\"New entry\" required> <button>Write</button></form><form method=\"post\" action=\"/logout\"><button>Sign out</button></form>")
}

fn write(req: Request, user: Str) -> Answer {
    let text = match req.form["text"] { some(given) => given, none => "" }
    db.exec("INSERT INTO entries VALUES ({user}, {text})")
    return redirect("/")
}
```

Start it with a password of at least 15 characters in `DOOM_SECRET_ANN_PASSWORD`. [`notes.doom`](../examples/notes.doom) lets people
join by themselves.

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
        let status = answer.status
        print("The weather service answered with {status}.")
        return
    }
    let weather = json.parse[Weather](answer.body)
    let place = weather.city
    let degrees = weather.degrees
    print("{place}: {degrees} degrees")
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
    match http.try_get("https://api.example.com/v1/forecast?city={city}") {
        some(answer) => {
            if answer.status == 200 { return json.read[Forecast](answer.body) }
            return none
        }
        none => { return none }
    }
}

fn tenths(number: Str) -> Str {
    match text.decimal(number, 1) {
        some(n) => {
            let sign = ""
            if n < 0 {
                sign = "-"
                n = 0 - n
            }
            let whole = n / 10
            let rest = n % 10
            return "{sign}{whole}.{rest}"
        }
        none => { return "?" }
    }
}

fn main() {
    for city in ["Oslo", "Turin"] {
        match load(city) {
            some(forecast) => {
                let degrees = tenths(forecast.now.temperature)
                let wind = match forecast.now.wind { some(speed) => tenths(speed), none => "unknown" }
                print("{city}: {degrees} degrees, wind {wind}")
            }
            none => print("{city}: no forecast right now")
        }
    }
}
```

This answer gives `Oslo: -3.5 degrees, wind unknown`:

```json
{ "id": 77.25, "city": "Oslo", "now": { "temperature": -3.46, "humidity": 0.81 }, "source": { "station": "18700" } }
```

If the server is down, sends an error page or changes the form of its data, the line says `no forecast right now`.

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
    let given = match req.headers["x-signature"] { some(text) => text, none => "" }
    if given != hmac(secret("WEBHOOK_KEY"), req.body) {
        log("a payment had a wrong signature")
        return not_found(html("<p>Nothing here.</p>"))
    }
    let payment = json.parse[Payment](req.body)
    let order = payment.order
    let cents = payment.cents
    // The same message may arrive twice, and counts once.
    db.exec("INSERT OR IGNORE INTO payments VALUES ({order}, {cents})")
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
