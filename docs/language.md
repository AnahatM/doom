# The language

The syntax follows Rust where both have the construct. There are no pointers, lifetimes, macros, null, exceptions or `unsafe`.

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
    let users = find(name)
    let count = len(users)
    respond(html("<h1>Results for {name}</h1><p>{count} match(es)</p>"))
    for user in users {
        let bio = match user.bio { some(text) => text, none => "no bio" }
        respond(html("<li>{bio}</li>"))
    }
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
| `Option[T]` | `some(x)` or `none`. A look-up in a map gives one, and `match` opens it |
| `struct` | named fields. Rows of a query and JSON are read into them |

Values do not change; `push` and `put` give a new list or map.

## Texts and lists

| Function | Gives |
| --- | --- |
| `text.split(s, by)`, `text.join(list, between)` | a list of parts, and one text from them |
| `text.trim(s)` | the text without spaces, tabs and line ends around it |
| `text.lower(s)`, `text.upper(s)` | the letters a to z changed; all others stay |
| `text.contains(s, part)`, `text.starts_with(s, part)`, `text.ends_with(s, part)` | `true` or `false` |
| `text.find(s, part)` | `Option[Int]`, the position of the first one |
| `text.decimal(s, places)` | `Option[Int]`, a decimal number in its smallest units: `"12.50"` with 2 places is 1250. It rounds |
| `text.replace(s, old, new)` | the text with every `old` replaced |
| `text.slice(s, from, to)`, `list.slice(l, from, to)` | the part from `from` up to but without `to` |
| `list.range(from, to)` | the numbers from `from` up to but without `to` |
| `list.sort(l)`, `list.reverse(l)` | a new list. Numbers and texts can be sorted |
| `list.contains(l, x)` | whether an Int, Bool, Str or Id is in the list |

```
for cell in text.split(line, ";") { print(text.trim(cell)) }
for i in list.range(0, len(items)) { print(items[i]) }
```

Positions count characters and begin at 0. A position outside stops the program (R002), as with `items[i]`.

What is made from untrusted text is untrusted too. A secret goes into none of these functions, because the parts would tell what it
is. A name that was changed no longer says who is signed in: a query needs `{user}` as the server passed it, not
`text.trim(user)`.

There are no floats. Count cents, or tenths of a degree, and let `text.decimal` read them. With 0 places it reads a whole number
like `int`, and gives `none` where `int` stops the program.

`text` and `list` can still be the names of variables, but not of modules.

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

A call that breaks `requires` stops with R042, and a result that breaks `ensures` with R043. `doom prove` tells you which contracts
cannot fail at all. [Contracts](contracts.md) has the rest.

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
| `secrets("NAME")` | the environment variable `DOOM_SECRET_NAME` |
| `exec("program")` | starting this program, without a shell |
| `http.serve("8080")` | a [web server](web.md) |
| `log` | records for the operator |

Something that is declared and never used does not compile either, so the list says what a program really does.

## Templates

`{name}` in a string stands for a value. What happens to it depends on where the string goes:

| Written | What the toolchain makes of it |
| --- | --- |
| `db.query("... WHERE name = '{name}'")` | a statement with a bound parameter |
| `html("<a title=\"{t}\" href=\"{url}\">{t}</a>")` | each value escaped for its place. An unsafe link becomes `about:invalid` |
| `http.get("https://api.example.com/users/{id}")` | one encoded piece of a URL. The server is always literal text |
| `print("key: {key}")` | `[REDACTED]` if the value is secret |

The full grammar and every built-in are in [SPEC.md](../SPEC.md), sections 3 to 8, 11 and 14.
