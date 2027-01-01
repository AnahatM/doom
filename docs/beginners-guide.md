# How to write programs in Doom: a beginner’s guide in five examples

Anahat Mudgal · Version 0.2.0 · January 2027

Doom is a programming language with built-in security. You write ordinary code, and a program with a known security flaw does not build. This guide
teaches the basics with five small programs. After it you can write one of your own that keeps data, reads files or answers a browser. You need no
security knowledge to follow it.

| Example | What the program does | What you learn |
| --- | --- | --- |
| 1. Split a bill | Divides a bill between friends | Variables, numbers, functions, `if`, promises |
| 2. Shopping list | Adds up prices and finds things | Structs, lists, loops, maps, `match` |
| 3. Diary | Keeps notes in files | Files, and asking for permission with `needs` |
| 4. Contact book | Stores phone numbers | Databases |
| 5. Message board | Shows a web page with a form | Web pages, and a way to accounts |

## Before you start

One command installs Doom. On Windows, in PowerShell:

```
irm https://raw.githubusercontent.com/doom-lang/doom/main/install.ps1 | iex
```

On macOS and Linux:

```
curl -fsSL https://raw.githubusercontent.com/doom-lang/doom/main/install.sh | sh
```

You can also try Doom first without installing anything: [the web site](https://doom.anahatmudgal.com/) has the whole compiler in it. The commands in
this guide are the same on every system. Writing and running a program takes three steps:

1. Write the program in a text file whose name ends in `.doom`, such as `bill.doom`.
2. Build it with `doom build bill.doom`. Doom checks the program and, if all is well, writes `bill.doomed`.
3. Run the built file with `doom run bill.doomed`.

`doom check bill.doom` looks for mistakes and writes nothing. In VS Code, Neovim and Sublime Text you see them while you type; `doom guide editors` says how.

Doom is an early preview: good for learning and experiments, and not yet for real services.

## Example 1: split a bill

This program divides a bill between friends and says what is left over. Save it as `bill.doom`.

```
module bill

// Divides the bill. Whole numbers only, so 100 / 3 is 33.
fn share(total: Int, people: Int) -> Int {
    return total / people
}

fn main() {
    let total = int(input("total"))
    let people = int(input("people"))
    if people < 1 {
        print("Somebody has to pay.")
        return
    }
    let each = share(total, people)
    let rest = total % people
    print("Each person pays {each}.")
    if rest > 0 {
        print("{rest} is left over.")
    }
}
```

Build it, then run it. Each `--input` gives the program one value:

```
doom build bill.doom
doom run bill.doomed --input total=100 --input people=3
```

It prints:

```
Each person pays 33.
1 is left over.
```

### The syntax

| Code | What it means |
| --- | --- |
| `module bill` | Every program starts with its name. Use the name of the file. |
| `// Divides the bill.` | A comment. Doom ignores the rest of the line. |
| `fn share(total: Int, people: Int) -> Int` | A function called `share`. It takes two whole numbers, and `-> Int` says that it gives one back. |
| `return total / people` | Ends the function and gives back the result. |
| `fn main()` | The program starts here. Every program has one `main`. |
| `let total = ...` | Makes a variable. Doom works out its type. To change it later, write `total = 5` without `let`. |
| `input("total")` | Reads the value given with `--input`. It is always text. |
| `int(...)` | Turns text into a whole number. |
| `if people < 1 { ... }` | Runs the block only if the condition is true. The braces are required. |
| `%` | The remainder of a division: `100 % 3` is 1. |
| `"Each person pays {each}."` | Puts the value of `each` into the text. The name of a variable can stand in the braces, or a field of it. Give anything else a name first, as `each` here. |

Doom has whole numbers only, so count money in cents if you need them.

### Make a mistake on purpose

Forget the first `int(...)` and write `let total = input("total")`. Doom does not build the program, and it says where to look:

```
bill.doom:15: error[B040]: argument 1 of 'share' is Int, found Str; read it with int(x), which stops if it is no number, or with text.decimal(x, 0), which gives an Option
bill.doom:16: error[B040]: '%' needs Int, found Str; read it with int(x), which stops if it is no number, or with text.decimal(x, 0), which gives an Option
build refused: no artifact was produced
```

`Str` is the type of text. The number after the file name is the line, and behind the semicolon stands what to do.

Wrong input is caught while the program runs. With `--input total=abc` it stops instead of guessing:

```
DOOMED[R040]: input is not an integer (execution stopped, fail-closed)
    at bill.doom:9 in main
```

**Your turn:** add a tip in percent. One way is to read the bill into `bill`, and then write `let tip = bill * int(input("tip")) / 100` and `let total = bill + tip`.

### Make it keep a promise

A function can say what it needs and what it promises. Write three more lines between the head of `share` and its body:

```
fn share(total: Int, people: Int) -> Int
    requires total >= 0
    requires people > 0
    ensures result <= total
{
    return total / people
}
```

`requires` is what the caller has to see to, and `ensures` is what the function gives in return. `result` is the value it returns. Now ask Doom which
of these can never go wrong:

```
doom prove bill.doom
```

It answers:

```
bill.doom:5: checked  requires  total >= 0
    the call in line 19, in 'main', does not show it: too little is known about 'total'
    write around line 19:
        if total >= 0 { ... }
bill.doom:6: proved   requires  people > 0
bill.doom:7: proved   ensures   result <= total
bill.doom:9: proved   division  total / people
bill.doom:20: proved   division  total % people
4 proved, 1 checked at run time
```

`people > 0` is proved, because `main` returns early if nobody pays. `total >= 0` is up to whoever types the number, so the machine checks it in every
call. With `--input total=-5` the program stops:

```
DOOMED[R042]: a function was called in a way that its contract forbids (execution stopped, fail-closed)
    at bill.doom:5 in share
    called at bill.doom:19 in main
```

**Your turn:** make it impossible to call `share` with a negative total. The answer says how. `if total < 0 { return }` in `main` does the same, and
then `doom prove` finds nothing left to check.

## Example 2: a shopping list

This program adds up a shopping list and tells you where to find something. Save it as `shopping.doom`.

```
module shopping

struct Item { name: Str, price: Int, count: Int }

fn cost(item: Item) -> Int {
    return item.price * item.count
}

fn main() {
    let items = [
        Item { name: "bread", price: 3, count: 2 },
        Item { name: "milk", price: 2, count: 4 },
    ]
    items = push(items, Item { name: "cake", price: 15, count: 1 })

    let total = 0
    for item in items {
        let price = cost(item)
        print("{item.name}: {price}")
        total = total + price
    }
    print("Total: {total}")

    let shelves = put(put(map(), "bread", "shelf 1"), "milk", "the fridge")
    let wanted = input("find")
    match shelves[wanted] {
        some(place) => print("{wanted} is in {place}."),
        none => print("No idea where {wanted} is.")
    }
}
```

Build it and run it:

```
doom build shopping.doom
doom run shopping.doomed --input find=milk
```

It prints:

```
bread: 6
milk: 8
cake: 15
Total: 29
milk is in the fridge.
```

With `--input find=soap` the last line is `No idea where soap is.`

### The syntax

| Code | What it means |
| --- | --- |
| `struct Item { name: Str, ... }` | Describes a thing with named parts, called fields. Here an item has a name, a price and a count. |
| `Item { name: "bread", price: 3, count: 2 }` | Makes one item. Every field needs a value. |
| `item.price` | Reads one field. |
| `[ ..., ... ]` | A list. All its items here have the type `Item`. |
| `items = push(items, ...)` | `push` makes a new list with one more item. Store it in the variable to keep it. |
| `for item in items { ... }` | Runs the block once for each item. |
| `"{item.name}: {price}"` | Puts a field of the item and a variable into a text. |
| `map()` | An empty map. A map finds a value by its name, like a phone book. |
| `put(m, "bread", "shelf 1")` | Makes a new map with one more entry. |
| `shelves[wanted]` | Looks something up. The answer is `some(...)` if it is there and `none` if it is not. |
| `match ... { some(place) => ..., none => ... }` | Says what to do in each of the two cases. |

### Make a mistake on purpose

Delete the `none` line. In many languages the program would run, and fail on the day somebody looks for soap. Doom asks for the missing case now:

```
shopping.doom:26: error[B001]: a match on an Option needs a 'some(name)' arm and a 'none' arm and no other, and a match on an enum needs an arm for each variant
build refused: no artifact was produced
```

If you have an answer for that case, there is a shorter way. `let place = shelves[wanted] ?? "nowhere"` gives the text behind `??` where nothing was found.

**Your turn:** print `Over budget!` if the total is more than 20.

## Example 3: a diary in files

This program writes a note for a day into a file and reads it back. Save it as `diary.doom`.

```
module diary
needs fs.read("diary/"), fs.write("diary/")

fn main() {
    let day = input("day")
    let text = input("text")
    if text != "" {
        fs.write("diary/{day}.txt", text)
        print("Saved.")
    }
    print(fs.read("diary/{day}.txt"))
}
```

Make the folder `diary` first, because the program doesn’t create it:

```
mkdir diary
doom build diary.doom
doom run diary.doomed --input day=monday --input "text=Planted tomatoes."
```

The build tells you what Doom protected on its own, in lines that say `hardened`:

```
diary.doom:8: hardened: fs.write(): dynamic path is confined to the declared roots at run time
diary.doom:11: hardened: fs.read(): dynamic path is confined to the declared roots at run time
built diary.doomed  signed=no  capabilities: fs.read("diary/"), fs.write("diary/")
```

The run prints:

```
Saved.
Planted tomatoes.
```

Run it again with only `--input day=monday`, and it reads the note from the file.

### The syntax

| Code | What it means |
| --- | --- |
| `needs fs.read("diary/"), fs.write("diary/")` | Asks for permission to read and write files, in this folder only. A program can’t touch any file without it. |
| `input("text")` | Gives empty text, `""`, if there is no `--input` with that name. |
| `text != ""` | True if the text is not empty. `!=` means “is different from” and `==` means “is the same as”. |
| `fs.write("diary/{day}.txt", text)` | Writes the text into the file. What was in the file before is replaced. |
| `fs.read(...)` | Reads the whole file as text. |

The `needs` line tells every reader what the program can do before they read the rest. The first two examples have no such line, so they can only calculate and print.

### Make a mistake on purpose

Delete the `needs` line and build again:

```
diary.doom:7: error[B010]: 'fs.write' needs capability 'fs.write', which this module does not declare
diary.doom:10: error[B010]: 'fs.read' needs capability 'fs.read', which this module does not declare
build refused: no artifact was produced
```

Now put the line back, build, and try to get out of the folder with `--input day=../contacts`. In file names `..` means “one folder up”, and attackers
use it to read files they shouldn’t see. The program has no check for this, and doesn’t need one:

```
DOOMED[R021]: path escapes the granted roots (execution stopped, fail-closed)
    at diary.doom:11 in main
```

**Your turn:** allow only small letters in the name of the day. Write `let day = expect(input("day"), "[a-z]+")`. `expect` stops the program if the
text doesn’t fit the pattern.

## Example 4: a contact book in a database

This program saves phone numbers in a database and finds them again. Doom has the SQLite database built in, so there is nothing to install. Save it as `contacts.doom`.

```
module contacts
needs db

migrate "001 contacts" {
    db.exec("CREATE TABLE contacts (id TEXT PRIMARY KEY, name TEXT NOT NULL, phone TEXT NOT NULL)")
}

struct Contact { name: Str, phone: Str }

fn add(name: Str, phone: Str) {
    let id = id.new()
    db.exec("INSERT INTO contacts (id, name, phone) VALUES ({id}, {name}, {phone})")
}

fn find(name: Str) -> List[Contact] {
    return db.query[Contact]("SELECT name, phone FROM contacts WHERE name = {name}")
}

fn main() {
    let name = input("name")
    let phone = input("phone")
    if phone != "" {
        add(name, phone)
    }
    let found = find(name)
    let count = len(found)
    print("Found: {count}")
    for contact in found {
        print("{contact.name}: {contact.phone}")
    }
}
```

Save a number first, then look it up:

```
doom build contacts.doom
doom run contacts.doomed --db contacts.db --input name=Ann --input phone=555-0101
doom run contacts.doomed --db contacts.db --input name=Ann
```

Both runs print:

```
Found: 1
Ann: 555-0101
```

`--db contacts.db` names the file that keeps the data. Without it, the database is empty at each start and gone at the end.

### The syntax

| Code | What it means |
| --- | --- |
| `needs db` | Asks for permission to use the database. |
| `migrate "001 contacts" { ... }` | Makes the table. It runs once for each database, before `main`. To change the table later, write a second one below it. |
| `fn add(name: Str, phone: Str)` | A function without `->` gives nothing back. |
| `id.new()` | Makes a random id for the new contact. Nobody can guess it. |
| `db.exec("...")` | Runs a database command that changes something. The commands are in SQL, the usual language of databases. |
| `db.query[Contact]("...")` | Asks the database for data and gives back a list of `Contact`. |
| `SELECT name, phone` | The columns, in the same order as the fields of the struct. |
| `WHERE name = {name}` | Puts the value into the query safely. It needs no quotes around it. |
| `List[Contact]` | The type “list of contacts”. |
| `len(found)` | How many items the list has. It also gives the length of a text. |

### Try to break in

The best-known attack on databases is SQL injection: somebody types a piece of SQL where a name should be. In a careless program, this one shows every contact:

```
doom run contacts.doomed --db contacts.db --input "name=x' OR '1'='1"
```

In Doom it prints `Found: 0`. Whatever people type stays a value and never becomes part of the command, so Doom looks for a person with this strange
name. A real name such as O’Brien works for the same reason.

### Make a mistake on purpose

Many tutorials number their records 1, 2, 3 with `id INTEGER PRIMARY KEY`. Whoever sees number 17 then knows that 16 exists. Doom refuses it and names the solution:

```
contacts.doom:5: error[B042]: the column 'id' numbers the records, so anyone can guess the others; make it 'TEXT PRIMARY KEY' or 'TEXT', and fill it with id.new()
build refused: no artifact was produced
```

**Your turn:** delete a contact if somebody runs the program with `--input delete=yes`. The command is `db.exec("DELETE FROM contacts WHERE name = {name}")`.

## Example 5: a message board on the web

This program is a small web site: a page with messages and a form to add one. The web server is part of Doom. Save it as `board.doom`.

```
module board
needs db, http.serve("8080")

route GET "/" public => show
route POST "/" public => add

migrate "001 messages" {
    db.exec("CREATE TABLE messages (name TEXT NOT NULL, text TEXT NOT NULL)")
}

struct Message { name: Str, text: Str }

fn main() {}

fn show(req: Request) -> Html {
    let messages = db.query[Message]("SELECT name, text FROM messages")
    let items = [html("<li><b>{m.name}</b>: {m.text}</li>") for m in messages]
    return html("""
        <!DOCTYPE html>
        <html lang="en">
        <head><title>Message board</title></head>
        <body>
        <h1>Message board</h1>
        <ul>{items}</ul>
        <form method="post" action="/">
            <input name="name" placeholder="Name">
            <input name="text" placeholder="Message">
            <button>Send</button>
        </form>
        </body>
        </html>
        """)
}

fn add(req: Request) -> Answer {
    let name = req.form["name"] ?? ""
    let text = req.form["text"] ?? ""
    db.exec("INSERT INTO messages (name, text) VALUES ({name}, {text})")
    return redirect("/")
}
```

Build it and run it:

```
doom build board.doom
doom run board.doomed --db board.db
```

It prints `serving http://127.0.0.1:8080` and keeps running. Open `http://localhost:8080/` in your browser and send a message. Only your own computer
can reach the page. Press Ctrl+C to stop the server.

### The syntax

| Code | What it means |
| --- | --- |
| `needs http.serve("8080")` | Asks for permission to be a web server on port 8080. |
| `route GET "/" public => show` | When a browser opens the page `/`, the function `show` answers. |
| `route POST "/" public => add` | When somebody sends the form, the function `add` answers. |
| `public` | Everybody may use this route. You always have to say who may, so no page is open by accident. |
| `fn main() {}` | Runs once, before the server starts. Here it has nothing to do. |
| `req: Request` | What the browser sent. `req.form` is a map with the fields of the form. |
| `req.form["name"] ?? ""` | The field with this name, or empty text if it is missing. |
| `[html("<li>...") for m in messages]` | A list with one piece of a page for each message. |
| `html("...")` | Makes a piece of a web page. Pieces can go into other pieces, as `{items}` does. |
| `"""` | Begins and ends a text of several lines. Quotation marks can stand in it as they are. |
| `redirect("/")` | Sends the browser back to the page. Its type is `Answer`. |

### Try to break in

Send this as a message:

```
<script>alert('hi')</script>
```

On a careless site this would run as code in the browser of every visitor. Here it appears on the page as plain text, because `html` makes every value
safe for the place where it stands.

A form that another web site sends to your board is refused too, with the answer 403. You wrote no code for either.

### Make a mistake on purpose

Opening a page should never change anything. Put `db.exec("DELETE FROM messages")` on a new first line of `show`, and Doom refuses the program:

```
board.doom:16: error[B012]: GET / runs db.exec(), but any web site can make a visitor's browser send a GET request; use a POST route for what changes something
build refused: no artifact was produced
```

**Your turn:** sort the messages by name. Add `ORDER BY name` at the end of the `SELECT` query.

### A nicer one, and one with accounts

You do not have to write pages by hand. This makes a folder with the same kind of board, which looks like a finished site, on a telephone too:

```
doom new board --web
cd board
doom dev --db board.sqlite
```

`doom dev` runs the program and starts it again whenever you save a file. The pages come from a library called `ui`: `doom guide ui` shows every table, form
and chart that it has, each with its code.

And this one lets people join with their e-mail address, sign in, and keep notes that nobody else can read:

```
doom new notes --login
cd notes
doom dev --db notes.sqlite --sessions notes.sessions --mail-folder mail
```

Choose *Join* and look into the folder `mail`. The mail with the link is there, because `--mail-folder` writes mail into files instead of sending it. One line in
`src/main.doom`, which begins with `login`, is all that the program says about accounts. Doom has the pages for passwords, lost passwords and codes from an app.
Take `owner = {user}` out of a query in `src/notes.doom`, and Doom refuses the program: it would show people the notes of others.

## Syntax on one page

| You want to | Write |
| --- | --- |
| Start a program | `module name`, then `fn main() { ... }` |
| Ask for permissions | `needs db, fs.read("diary/")` |
| Make a variable | `let count = 5` |
| Change it | `count = count + 1` |
| Put a value into a text | `"Hello {name}"` |
| Join two texts | `"code " + code` |
| Cut a text into parts | `text.split(line, ",")` |
| Look for something in a text | `text.contains(line, "milk")` |
| Decide | `if count > 3 { ... } else { ... }` |
| Repeat while something is true | `while count > 0 { ... }` |
| Go through a list | `for name in names { ... }` |
| Count from 0 to 9 | `for i in list.range(0, 10) { ... }` |
| Go through a map | `for name, age in ages { ... }` |
| Sort a list | `list.sort(names)` |
| Take the first item of a list | `names[0]` |
| Write a function | `fn double(n: Int) -> Int { return n * 2 }` |
| Describe a thing | `struct Pet { name: Str, age: Int }` |
| Copy a thing with one change | `pet with { age: 4 }` |
| Use a value that may be missing | `x ?? 0`, or `match x { some(v) => v, none => 0 }` |
| Make a list from another list | `[name for name in names if name != ""]` |
| Check the form of a text | `expect(input("code"), "[a-z]+")` |
| Say what a function needs | `requires people > 0` |
| Say what a function promises | `ensures result >= 0` |

In a condition, `&&` means “and”, `||` means “or”, and `!` means “not”. The types you met are `Int` (whole number), `Str` (text), `Bool` (`true` or
`false`), `List[...]`, `Map[...]`, `Option[...]` (a value or `none`), `Id`, `Html` and your own structs.

## When Doom says no

A code that starts with B comes from the build, and a code that starts with R comes from a running program. These are the ones that beginners are likely to meet:

| Code | What happened | What to do |
| --- | --- | --- |
| B001 | Doom can’t read the line | Look for a missing bracket, comma or `none` |
| B002 | A variable has no value yet | Write `let` first |
| B010 | The program does something it didn’t ask for | Add it to `needs` |
| B013 | The program asks for something it doesn’t use | Remove it from `needs` |
| B020 | SQL was glued together with `+` | Write one text with `{name}` in it |
| B033 | A password is written in the program | Read it with `secret("NAME")` |
| B040 | The types don’t fit | Convert with `int(...)` or `str(...)`, or use `match` |
| B043 | A call always breaks a promise | Look at the values in the message |
| R002 | A position outside of a list | Compare with `len(...)` first |
| R003 | Division by zero | Check with `if` first |
| R010 | The program ran too long | Look for a `while` that never ends |
| R040 | Input has the wrong form | Run it again with input that fits |
| R042, R043 | A `requires` or an `ensures` did not hold | Check the value before the call, or correct the function |
| R050 | A file or the database didn’t work | Check that the folder and the file exist |

For more about any code, ask Doom. For a build error it also shows a wrong and a right program:

```
doom explain B042
```

All guides are part of the command, so you can read them without a network. `doom guide` lists them, and this prints one:

```
doom guide language
```

## Where to go next

- Start a project of your own with `doom new shop`. It makes a folder with a program and a test, and the other kinds are `--web`, `--login`, `--api` and `--tool`.
- Write tests for your functions with `doom test`. It also makes up values of its own and looks for one that breaks a promise.
  `examples/notes_test.doom` has some tests.
- Prove more: every sum, limit and position in `examples/bank.doom` is proved.
- Split a larger program into several files. The folder `examples/package` shows how.
- Look up a rule in `SPEC.md`, the full description of the language.
