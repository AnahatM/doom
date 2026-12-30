---
name: doom
description: Write, check, test and run programs in Doom, a language with built-in security. Use when a task touches `.doom` files, a `Doomfile` or `Deployfile`, a Doom error code such as B030, J002 or R021, or when somebody asks for a program or web service in Doom.
---

# Doom

Doom looks like Rust and has no pointers, lifetimes, macros, null or `unsafe`. You write no security code. The compiler repairs or
refuses every flaw it knows, and the runtime checks again. **An error is about the program, so change the program.** Nothing
switches a rule off.

## Set up

If `doom --version` fails, install it: `curl -fsSL https://raw.githubusercontent.com/AnahatM/doom/main/install.sh | sh`, on Windows
`irm https://raw.githubusercontent.com/AnahatM/doom/main/install.ps1 | iex`. Tell the person before you do.

## Work like this

1. `doom new <name>` for a new package, or read the `Doomfile` of the one that is there.
2. Edit, then `doom check --json`. It reports everything at once: `findings` with `file`, `line`, `code`, `message` and `fix`, and `rules` with a
   wrong and a right program for each code. `doom explain B035` shows one.
3. `doom fmt`, `doom test`, `doom build`, `doom run app.doomed --input name=value`.

Do not widen `[grants]` in the `Doomfile`, change an approval or read a `*.doomkey` to get past an error. Ask the person.

## A program

```rust
module users
needs db, log

struct User { id: Id, name: Str, age: Option[Int] }

fn find(name: Str) -> List[User] {
    return db.query[User]("SELECT id, name, age FROM users WHERE name = {name}")
}

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS users (id TEXT PRIMARY KEY, name TEXT, age INTEGER)")
    let name = input("name")
    let id = id.new()
    db.exec("INSERT INTO users (id, name) VALUES ({id}, {name})")
    for user in find(name) {
        let age = match user.age { some(years) => "{years}", none => "unknown" }
        respond(html("<li>{name}: {age}</li>"))
    }
    log("done")
}
```

## Write this

| Write | Not |
| --- | --- |
| `let n = 0`, then `n = n + 1` | `let mut`, `n += 1` |
| `"{name}"`, a hole holds one variable | `"{user.name}"`, `"{a + 1}"`, `format!` |
| `for x in items { }`, `for i in list.range(0, n) { }` | `for i in 0..n` |
| `match form["name"] { some(text) => text, none => "" }` | `form["name"]` as a Str, `?`, `unwrap` |
| `fn f(xs: List[Str]) -> Option[Int]` | `Vec<String>`, `<T>`, a function without types |
| `push(list, x)` and `put(map(), "k", v)`, which give a new value | `list.push(x)` |
| `return x` | a last expression without `return` |
| `{{` and `}}` for braces in a string | `\{` |
| `if n < 2 { return n }` | `if (n < 2)`, `else if let` |

Integers are 64 bits and stop the program when they overflow. There are no floats: count cents, and read `"12.50"` with
`text.decimal(text, 2)`, which gives an `Option[Int]`. Values never change.

## What each error wants

| Code | Do this |
| --- | --- |
| B010, B011 | Add the capability to `needs` of this module, as narrow as possible: `fs.read("data/")` |
| B013 | Remove what `needs` lists and nothing uses |
| B020 | Write the SQL, pattern, server or program name as literal text, and put values into `{holes}` |
| B030 | Do not send, store or show the secret. For a call to a server use `net.key` |
| B031 | Name the server in the source. The visitor may choose the path |
| B033 | Move the key to `secret("NAME")` and `DOOM_SECRET_NAME`. If it is harmless, rename the variable |
| B035 | Add `AND owner = {user}`. `user` is the second parameter of the handler |
| B036 | Compare secrets with `secret.equals(a, b)` or `password.verify` |
| B042 | `id TEXT PRIMARY KEY` with `id.new()`, and `Id` in the struct |
| B043 | This call always breaks a contract, and the message has the values. Correct the call, not the contract |
| B044 | A contract only looks at values. Move `print`, `db` and calls of the function itself out of it |

## Web

```rust
module hello
needs http.serve("8080")

route GET "/" public => home
route POST "/" public => greet

fn home(req: Request) -> Html {
    return html("<form method=\"post\" action=\"/\"><input name=\"name\"> <button>Go</button></form>")
}

fn greet(req: Request) -> Html {
    let name = match req.form["name"] { some(text) => text, none => "" }
    return html("<h1>Hello, {name}</h1>")
}

fn main() {}
```

Every route says `public`, `login` or `guard(f)`. For accounts write `login "/login" => account, sign_in` and let Doom make form,
session and cookie. GET routes change nothing. After a POST return `redirect("/")`. For pictures and downloads return
`file("pictures/{name}")`, with `fs.read("pictures/")` in `needs`; it answers 404 if there is no such file. Scripts and event handlers in pages are refused.

## Other servers

`http.get` and `http.post` stop the program if the server fails, and `json.parse[T]` stops it if the JSON differs from `T` in any way. For an API of
somebody else use `http.try_get` or `http.try_post`, then `json.read[T]`. Both give an `Option`:

```rust
module prices
needs net("https://api.example.com")

struct Price { name: Str, price: Str }

fn main() {
    let body = match http.try_get("https://api.example.com/price") { some(r) => r.body, none => "" }
    let price = match json.read[Price](body) { some(p) => text.decimal(p.price, 2), none => none }
    print(match price { some(cents) => "{cents} cents", none => "no price" })
}
```

Fields that `T` does not have are ignored. A field that may be missing is an `Option`. A number with a fraction goes into a `Str`.

## Contracts

Write them for amounts, limits, positions and state that must not go wrong. The machine checks each one for every call.

```rust
module bank

fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0 && amount <= balance
    ensures result >= 0
{
    return balance - amount
}

fn main() {
    let balance = 5000
    let amount = int(input("amount"))
    if amount > 0 && amount <= balance { balance = withdraw(balance, amount) }
    print(balance)
}
```

A broken `requires` stops the program with R042, a broken `ensures` with R043. `doom prove` lists what is `proved`, and what is only
`checked` while the program runs. An `if` before the call often gives the missing proof. A contract makes no text trusted.
Do not remove or weaken one to get past an error.

## Tests

`src/main_test.doom` with `fn test_name() -> Bool`, or `fn r021_name()` for a test that has to be stopped with that code. Tests have an empty
database, and reach no server.

`fn test_name(n: Int, title: Str) -> Bool` runs a hundred times with other values, and a `requires` says which ones it is meant for. `doom test`
also tries every function with a contract that only looks at values, without a test. A failure shows the smallest values: correct
the program, or the `requires` if the values make no sense, and repeat it with the `--seed` that is shown.

## More

`docs/language.md`, `docs/contracts.md`, `docs/cookbook.md` (whole programs to copy), `docs/web.md`, `docs/packages.md`, `docs/errors.md`, and `SPEC.md`, which counts
where they differ.
