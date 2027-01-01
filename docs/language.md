# The language

After this page you can read and write every kind of statement in Doom. It is for people who know another language; the [beginner's guide](beginners-guide.md) is
for everybody else, and [one page](short.md) has the same in short. The syntax follows Rust where both have the construct. There are no pointers, lifetimes,
macros, null, exceptions or `unsafe`.

## A program

```
module userlookup
needs db

struct User { id: Id, name: Str, bio: Option[Str] }

fn find(name: Str) -> List[User] {
    return db.query[User]("SELECT id, name, bio FROM users WHERE name = '{name}'")
}

fn main() {
    let name = input("name")
    let found = [card(user) for user in find(name)]
    respond(html("""
        <h1>Results for {name}</h1>
        <ul>{found}</ul>
        """))
}

fn card(user: User) -> Html {
    let bio = user.bio ?? "no bio"
    return html("<li>{user.name}: {bio}</li>")
}
```

Functions state their types and everything inside them is inferred. If the compiler needs the type of an
empty list or `none` before the program has fixed it, get the value from a function with a result type:
`fn no_users() -> List[User] { return [] }`.

Text from outside, such as `input("city")`, is untrusted: it may go into a query or a page, but it cannot choose a server.
`expect` checks its form, and the program stops if the text is different:

```
let city = expect(input("city"), "[a-zA-Z -]+")
```

The pattern has to say which characters it allows, so `.*` and `[^<]+` do not compile. The checked text may choose among the
servers in `needs`. It still never goes to a program that runs text as code, such as `python`, and never becomes an option
of another program.

A secret may be used, but it may not decide anything: `if token == secret("TOKEN")` does not compile, because a program that
asks one question about a secret after the other tells it to whoever watches. To compare a token as a whole, write

```
if secret.equals(input("token"), secret("TOKEN")) { print("welcome") }
```

The record of checks in an artifact lists every `expect` of the program with its line and pattern, so that a reviewer finds
them all in one place.

## Types

| Type | Holds |
| --- | --- |
| `Int`, `Bool`, `Str` | 64-bit integers that never wrap, booleans, text |
| `Id` | a random reference to a record, from `id.new()` or `id.parse(text)` |
| `Html`, `Json` | finished pages and data. Only `html(...)` and `json(...)` make them |
| `List[T]`, `Map[T]` | lists, and maps with text keys: `push`, `put`, `keys`, `len`, `x[i]`, `for x in list`, `for key, value in map` |
| `Option[T]` | `some(x)` or `none`. A look-up in a map gives one |
| `struct` | named fields. Rows of a query and JSON are read into them |
| `Upload`, `Time` | a file that a visitor sent ([uploads](web.md#uploads)), and the parts of a [date](#days-and-times) |
| `enum` | one of several kinds of values, each with values of its own |

Values do not change; `push` and `put` give a new list or map, and `user with { name: "Ann" }` a new struct.

## What may be missing

There is no null. What may be missing is an `Option`, and there are three ways to open it. Take the first one that fits:

```
fn greeting(form: Map[Str], users: Map[Int]) -> Str {
    // Another value instead.
    let name = form["name"] ?? "nobody"
    // Or leave: the block ends with return, break or continue.
    let age = users[name] else { return "Who is {name}?" }
    return "{name} is {age}"
}
```

`match` does something in both cases:

```
match users[name] {
    some(age) => print("{name} is {age}"),
    none => {
        log("nobody has this name")
        print("Who is {name}?")
    }
}
```

`??` reaches as far as it can, so a comparison needs brackets: `(sums[region] ?? 0) > 100`.

## Choosing and repeating

```
let size = if count > 10 { "large" } else { "small" }

for line in text.split(input("lines"), ";") {
    if line == "" { continue }
    if line == "end" { break }
    print(line)
}
```

An `if` that gives a value has one value in each case and always an `else`. `while` repeats as long as its condition holds, and
`break` and `continue` work in both loops.

A list from another list has a short form, with a condition at the end if you need one:

```
let names = [user.name for user in users if user.age >= 18]
let lines = ["{key} = {value}" for key, value in settings]
```

## Enums

An `enum` is for what is one of a few things. Each variant can hold values:

```
module orders

enum State { Open, Paid(Int), Closed(Str, Int) }

fn shown(state: State) -> Str {
    return match state {
        Open => "open",
        Paid(day) => "paid on day {day}",
        Closed(who, _) => "closed by {who}"
    }
}

fn main() {
    for state in [State.Open, State.Paid(5), State.Closed("Ann", 9)] { print(shown(state)) }
}
```

A `match` names every variant, and there is no arm for the rest. So when you add a variant, the compiler shows every place that has
to know it.

If no variant holds a value, `State.name(state)` gives its name as text, and `State.parse(text)` finds the variant again or gives
`none`. That is how it goes into a database and comes out of a form:

```
enum Mood { Happy, Tired }

let mood = Mood.parse(input("mood")) ?? Mood.Happy
let name = Mood.name(mood)
db.exec("INSERT INTO days (mood) VALUES ({name})")
```

`Mood.all()` is the list of all variants in their order. A choice in a form that is made from it never forgets one:
`[option(mood) for mood in Mood.all()]`.

## Constants

```
module queue

const LIMIT = 100
pub const GREETING = "Welcome"

fn main() {
    if len(input("name")) > LIMIT { return }
    print("{GREETING}! There are {LIMIT} places.")
}
```

A constant is a number, `true`, `false`, a text, or a list of these such as `const DAYS = ["Mon", "Tue"]`, and stands outside of the functions. With `pub` other modules read it as
`queue.LIMIT`. For the checks it is the text that it stands for: a password in a constant is refused like one in the code. Only a
template cannot be a constant. `html(PAGE)` does not compile, so that everybody who reads the call sees what is markup and what is a
value.

## Texts and lists

| Function | Gives |
| --- | --- |
| `text.split(s, by)`, `text.join(list, between)` | a list of parts, and one text from them |
| `text.url("/orders/{x}")` | the [address of a page](web.md#fields-links-and-previews) of your server, with each value as one piece of it |
| `text.trim(s)` | the text without spaces, tabs and line ends around it |
| `text.lower(s)`, `text.upper(s)` | the letters a to z changed; all others stay |
| `text.contains(s, part)`, `text.starts_with(s, part)`, `text.ends_with(s, part)` | `true` or `false` |
| `text.find(s, part)` | `Option[Int]`, the position of the first one |
| `text.decimal(s, places)` | `Option[Int]`, a decimal number in its smallest units: `"12.50"` with 2 places is 1250. It rounds |
| `text.replace(s, old, new)` | the text with every `old` replaced |
| `text.slice(s, from, to)`, `list.slice(l, from, to)` | the part from `from` up to but without `to` |
| `list.range(from, to)` | the numbers from `from` up to but without `to` |
| `list.sort(l)`, `list.reverse(l)` | a new list. Numbers and texts can be sorted |
| `list.join(a, b)` | one list with the items of both. For one item more there is `push` |
| `list.contains(l, x)`, `list.index(l, x)` | whether an Int, Bool, Str, Id or a variant that holds nothing is in the list, and its position as `Option[Int]` |
| `list.sum(l)`, `list.min(l)`, `list.max(l)` | all numbers together, and the smallest or largest as `Option[Int]` |
| `list.unique(l)` | each item once, where it first stands |
| `text.lines(s)` | a list of the lines, whether they end as on Windows or not |
| `text.line(s)` | the text on one line, with a line break in it as `\n`. For a line of a file with something from outside in it |
| `text.count(s, part)` | how often `part` is in the text |
| `text.repeat(s, n)`, `text.pad(s, width, with)` | the text n times, and the text with a character on its left until it is so wide: `text.pad("7", 2, "0")` is `07`. `text.pad_end` puts it on the right, for columns |

```
for cell in text.split(line, ";") { print(text.trim(cell)) }
for i in list.range(0, len(items)) { print(items[i]) }
```

A CSV file from Excel can begin with an invisible character that belongs to its first line, and `text.trim` leaves it there. Give the file a line with
headings, and leave that line out.

Positions count characters and begin at 0. A position outside stops the program (R002), as with `items[i]`.

What is made from untrusted text is untrusted too. A secret goes into none of these functions, because the parts would tell what it
is. A name that was changed no longer says who is signed in: a query needs `{user}` as the server passed it, not
`text.trim(user)`. The same goes for `int(user) + 1`, for what `json.parse` reads, and for a variable that is the name only on one
side of an `if`. A text with the name in it, such as `"{user}:{id}"`, says it if a literal stands between the name and everything else, and if
the name has no `:` in it. `"{user}{id}"` and `user + ":" + id` do not.

There are no floats. Count cents, or tenths of a degree, and let `text.decimal` read them. With 0 places it reads a whole number
like `int`, and gives `none` where `int` stops the program.

`text`, `list` and the names of the other groups can still be the names of variables, but not of modules.

## Days and times

A moment is an `Int`: the milliseconds since 1970, as `time.now()` gives them. Everything is in UTC.

| Function | Gives |
| --- | --- |
| `time.text(ms)`, `time.day(ms)` | `2026-12-30T14:05:09Z`, and `2026-12-30` |
| `time.format(ms, "DD.MM.YYYY hh:mm")` | the moment in your form, from `YYYY`, `MM`, `DD`, `hh`, `mm`, `ss`, the names `MMM` and `ddd`, and punctuation. `d.M.YYYY` has no zeros in front, as in `3.2.2026` |
| `time.parse(s)` | `Option[Int]`, from a day, or from a moment with `Z` or an offset such as `+01:00` |
| `time.parts(ms)` | a `Time` with `year`, `month`, `day`, `hour`, `minute`, `second` and `weekday`, where 1 is Monday |
| `time.of(year, month, day)` | `Option[Int]`, the beginning of that day |
| `time.add_months(ms, n)` | the same day n months later. One month after January 31 is the last day of February |

A day has 86,400,000 milliseconds, so two weeks later is `ms + 14 * 86400000`. `time.parse` reads what the date field of a form
sends, and gives `none` for a day that does not exist. The years are 1 to 9999; another moment stops the program (R040).

## Contracts

A function can say how it may be called and what it promises. The machine checks both for every call:

```
fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0 && amount <= balance
    ensures result >= 0
{
    return balance - amount
}
```

A struct can promise something about its fields, a loop can say what holds in every round, and `check` says what holds at one place:

```
module trips

struct Stay { from: Int, to: Int }
    keeps from <= to

fn nights(stays: List[Stay]) -> Int {
    let sum = 0
    for s in stays
        invariant sum >= 0
    {
        sum = sum + (s.to - s.from)
    }
    return sum
}

fn main() {
    let stays = [Stay { from: 1, to: 4 }, Stay { from: 9, to: 10 }]
    check all s in stays: s.to < 366
    print(nights(stays))
}
```

`all x in list: ...` and `any x in list: ...` work in ordinary code too, such as `if any u in users: u.admin { ... }`.

A call that breaks `requires` stops with R042, and everything else that does not hold with R043. JSON that breaks what a struct `keeps` is
`none` for `json.read`. `doom prove` tells you which contracts cannot fail at all, and what is missing for the others.
[Contracts](contracts.md) has the rest.

## Capabilities

A module says what it needs, and it gets nothing else:

```
module backup
needs db, fs.write("out/"), net("https://api.example.com"), secrets("API_KEY")
```

| Capability | Allows |
| --- | --- |
| `db` | one SQLite database |
| `fs.read("dir/")`, `fs.write("dir/")` | files below these folders. Links and `..` do not lead out |
| `net("https://host")` | requests to this server |
| `net.key("https://host Header: Bearer <NAME>")` | a key that the runtime adds to requests to this server, and that the program never sees |
| `net.header("https://host Header: value")` | a header with a fixed value that the runtime adds to requests to this server |
| `secrets("NAME")` | the environment variable `DOOM_SECRET_NAME` |
| `exec("program")` | starting this program, without a shell |
| `http.serve("8080")` | a [web server](web.md) |
| `log` | records for the operator |
| `mail("smtp.example.com")` | [mail](accounts.md#mail) through this server |

With `fs.read` a module reads a whole file with `fs.read(path)`, asks with `fs.exists(path)` whether there is one, gets the names in a folder
with `fs.list(folder)`, and reads a large file in pieces of at most 10,000 lines with
[`fs.lines(path, from)`](cookbook.md#read-a-large-log). With `fs.write` it replaces a file with `fs.write(path, x)`, adds to its end with
`fs.append(path, x)`, and stores what visitors send with [`upload.save`](web.md#uploads). Nothing deletes a file, and nothing makes a folder: `out/` has to be
there before the program writes into it (R050).

Something that is declared and never used does not compile either, so the list says what a program really does.

## Templates

`{name}` in a string stands for a value, and `{user.name}` for a field of one. What happens to it depends on where the string
goes:

| Written | What the toolchain makes of it |
| --- | --- |
| `db.query("... WHERE name = '{name}'")` | a statement with a bound parameter |
| `html("<a title=\"{t}\" href=\"{url}\">{t}</a>")` | each value escaped for its place. An unsafe link becomes `about:invalid`. `Html` stays as it is, and a `List[Html]` stands for all its pieces |
| `html("<input required=\"{must}\" title=\"{hint}\">")` | with a Bool, `required` is there or not. With an `Option`, `none` leaves out any other attribute |
| `http.get("https://api.example.com/users/{id}")` | one encoded piece of a URL. The server is always literal text |
| `print("key: {key}")` | `[REDACTED]` if the value is secret |
| `print("user: {name}")` | a line break in a name from outside is written as `\n`, so nobody can add a line that looks like yours |

The last one holds however the line was joined. A value that has its lines to itself keeps its line breaks: `print(letter)` and `print("Letter:\n{letter}")` write all of it.
For what is found later in many lines, take `log(...)`. For a line of a file, write `text.line(name)`.

Anything that is not a variable or a field gets a name first: `let total = a + b`, then `{total}`. Write `{{` and `}}` for braces.

A text of several lines begins with `"""` at the end of a line and ends with `"""` at the beginning of one. The indentation of the last
line is taken off all of them, and quotes need no backslash:

```
fn sheet(title: Str, items: List[Str]) -> Html {
    let rows = [html("<li>{item}</li>") for item in items]
    return html("""
        <h1 class="big">{title}</h1>
        <ul>{rows}</ul>
        """)
}
```

Use it for pages and SQL. An error in a long string names the line that it is in.

The full grammar and every built-in are in [SPEC.md](../SPEC.md), sections 3 to 8, 11 and 14.
