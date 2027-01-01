# Error codes

Each message of Doom has a code. `doom explain B030` shows the same text in the terminal, and `doom explain --json` gives all of it as data.

<!-- Written by docs/errors.py. Change the texts in crates/doom-cli/src/explain.rs. -->

| Build errors | |
| --- | --- |
| [B001](#b001) | the program or the Doomfile cannot be read |
| [B002](#b002) | a variable may have no value |
| [B003](#b003) | this function cannot be called like that |
| [B004](#b004) | main or a test has the wrong form |
| [B005](#b005) | a name is used twice |
| [B010](#b010) | the module does not declare what it does |
| [B011](#b011) | the resource is not one that was declared |
| [B012](#b012) | a GET request, or a tool that only reads, changes something |
| [B013](#b013) | something is declared and never used |
| [B014](#b014) | nobody approved the rules in the Doomfile |
| [B015](#b015) | a dependency is not the one that was added |
| [B020](#b020) | text that acts as code is put together while the program runs |
| [B021](#b021) | a value stands where it cannot be made safe |
| [B022](#b022) | text from outside can become a command |
| [B030](#b030) | a secret would leave the program |
| [B031](#b031) | text from outside chooses a server, or who gets a mail |
| [B032](#b032) | the key of hmac is not a secret |
| [B033](#b033) | a key or password is written in the source |
| [B034](#b034) | hash is too fast for a password |
| [B035](#b035) | this could show or change what belongs to somebody else |
| [B036](#b036) | a secret decides what the program does |
| [B040](#b040) | the types do not fit |
| [B041](#b041) | nobody looks at the answer |
| [B042](#b042) | records are numbered, and the number is used as a reference |
| [B043](#b043) | a contract is broken every time |
| [B044](#b044) | a contract does something, or needs itself |
| [B045](#b045) | something about a person would go to an AI model |
| [B046](#b046) | a statement does not fit the tables |

| Judgment failures | |
| --- | --- |
| [J001](#j001) | the artifact is malformed |
| [J002](#j002) | the artifact was changed after it was built |
| [J003](#j003) | nobody you trust signed the artifact |
| [J004](#j004) | the bytecode has an illegal instruction |
| [J005](#j005) | the bytecode would corrupt its stack |
| [J006](#j006) | the bytecode does more than it declares |
| [J007](#j007) | the artifact is for another version of Doom |
| [J008](#j008) | the artifact needs more than the policy allows |
| [J009](#j009) | the artifact has a known flaw |
| [J010](#j010) | nobody approved the rules in the Doomfile or Deployfile |
| [J011](#j011) | this server has not deployed the program as it is |
| [J012](#j012) | the program does not fit this server |

| Stops at run time | |
| --- | --- |
| [R001](#r001) | a number became too large |
| [R002](#r002) | there is no such item |
| [R003](#r003) | division by zero |
| [R004](#r004) | a value has the wrong type |
| [R005](#r005) | a variable has no value |
| [R010](#r010) | the program took too many steps |
| [R011](#r011) | functions call each other too deeply |
| [R012](#r012) | a value is too large |
| [R020](#r020) | the program may not do that |
| [R021](#r021) | the path leads out of its directory |
| [R030](#r030) | a secret would have left the program |
| [R031](#r031) | text that is not constant would have run as code |
| [R032](#r032) | text from outside chose a server, or who gets a mail |
| [R033](#r033) | an argument from outside looks like an option |
| [R034](#r034) | a value stood where HTML is not safe |
| [R035](#r035) | the key of hmac was not a secret |
| [R036](#r036) | a password was hashed too fast |
| [R037](#r037) | this could have shown what belongs to somebody else |
| [R038](#r038) | a secret was about to decide what the program does |
| [R040](#r040) | a value did not pass its check |
| [R041](#r041) | the number of a record was used as a reference |
| [R042](#r042) | a function was called in a way that its contract forbids |
| [R043](#r043) | a function did not keep its contract |
| [R044](#r044) | something about a person would have gone to an AI model |
| [R046](#r046) | the migrations do not fit what ran on this database |
| [R050](#r050) | something outside the program failed |
| [R099](#r099) | Doom itself failed |

## Build errors

`doom build` found a flaw or a mistake, and wrote no artifact. Exit code 1.

### B001

**The program or the Doomfile cannot be read.**

The text does not follow the grammar, names a capability that does not exist, or is larger than the machine allows. A route that does not say who may use it is also an error here, so that nobody opens a page to everyone by forgetting a word.

**Fix:** Correct the place that the message names: it says what can stand there, and what Doom has for a form of another language. doom guide --short has a table of them. A route needs one of the words public, guard(function) or login. A job is written every "10m" =&gt; work or daily "03:00" =&gt; work, beside a route. A hole in a string holds a variable or a field, as in \{user.name\}.

Wrong:

~~~rust
module shop
needs http.serve("8080")

route GET "/" => home

fn main() {}

fn home(req: Request) -> Html { return html("<h1>Shop</h1>") }
~~~

Right:

~~~rust
module shop
needs http.serve("8080")

route GET "/" public => home

fn main() {}

fn home(req: Request) -> Html { return html("<h1>Shop</h1>") }
~~~

### B002

**A variable may have no value.** [CWE-457](https://cwe.mitre.org/data/definitions/457.html)

The variable is not set on every path that leads to its use, or it was never declared.

**Fix:** Give the variable a value with let before the branch, or in every branch.

Wrong:

~~~rust
module price
fn main() {
    if input("size") == "large" { let price = 12 }
    print(price)
}
~~~

Right:

~~~rust
module price
fn main() {
    let price = 8
    if input("size") == "large" { price = 12 }
    print(price)
}
~~~

### B003

**This function cannot be called like that.**

No function has this name, it is private to another module, or it takes another number of arguments.

**Fix:** Check the spelling and the arguments. A function of another module needs pub fn there, import here, and its module's name in the call: util.clean(x).

Wrong:

~~~rust
module greet
fn main() { print(greeting("Ann")) }

fn greeting(name: Str, polite: Bool) -> Str { return "Hello {name}" }
~~~

Right:

~~~rust
module greet
fn main() { print(greeting("Ann", true)) }

fn greeting(name: Str, polite: Bool) -> Str { return "Hello {name}" }
~~~

### B004

**Main or a test has the wrong form.**

A program starts at main, which takes nothing and returns nothing. A file named \*\_test.doom has no main. Each test\_... answers Bool and may take Int, Bool, Str or lists of these, for which many values are tried; r020\_... takes nothing and must be stopped with R020.

**Fix:** Add fn main() \{ ... \} to the entry file. Read what the program needs with input(name). In a file with tests, write fn test\_something() -&gt; Bool.

Wrong:

~~~rust
module hello
fn main(name: Str) { print(name) }
~~~

Right:

~~~rust
module hello
fn main() { print(input("name")) }
~~~

### B005

**A name is used twice.**

Two things have the same name, or a name hides something built in or imported, an enum or a constant. Which one is meant would depend on the reader. The same goes for two routes that one request could match. A job that stands there twice would run twice.

**Fix:** Rename one of them.

Wrong:

~~~rust
module twice
fn main() { print(size()) }
fn size() -> Int { return 1 }
fn size() -> Int { return 2 }
~~~

Right:

~~~rust
module twice
fn main() { print(size()) }
fn size() -> Int { return 1 }
fn large_size() -> Int { return 2 }
~~~

### B010

**The module does not declare what it does.** [CWE-250](https://cwe.mitre.org/data/definitions/250.html)

Files, databases, networks, programs and secrets are out of reach until the module asks for them, so that a reader sees at the top what the code can do, and a library cannot do more than it says.

**Fix:** Add the capability to needs at the top of this module, with the smallest resource that is enough. If a Doomfile refuses it, that is a decision of whoever deploys the program: do not widen \[grants\] without asking them.

Wrong:

~~~rust
module setup
fn main() { db.exec("CREATE TABLE notes (text TEXT)") }
~~~

Right:

~~~rust
module setup
needs db
fn main() { db.exec("CREATE TABLE notes (text TEXT)") }
~~~

### B011

**The resource is not one that was declared.** [CWE-250](https://cwe.mitre.org/data/definitions/250.html)

The module declares the capability, but not for this host, path, program or secret.

**Fix:** Correct the resource in the call, or add exactly this resource to needs. A path is relative and stays inside its directory.

Wrong:

~~~rust
module report
needs fs.read("data/")
fn main() { print(fs.read("private/notes.txt")) }
~~~

Right:

~~~rust
module report
needs fs.read("data/")
fn main() { print(fs.read("data/notes.txt")) }
~~~

### B012

**A GET request, or a tool that only reads, changes something.** [CWE-352](https://cwe.mitre.org/data/definitions/352.html)

Browsers, search engines and link previews send GET requests on their own, and any other site can make a visitor's browser send one. In the same way an AI agent calls a tool that says 'reads' without asking anybody, and the guard of a tool runs for every list of the tools.

**Fix:** Make the route a POST and send it from a form. If it only asks another server and changes nothing here, let it say aside. Leave out 'reads' if the tool changes something, and let the guard only look.

Wrong:

~~~rust
module list
needs db, http.serve("8080")

route GET "/clear" public => clear

fn main() { db.exec("CREATE TABLE items (name TEXT)") }

fn clear(req: Request) -> Html {
    db.exec("DELETE FROM items")
    return html("<p>Done</p>")
}
~~~

Right:

~~~rust
module list
needs db, http.serve("8080")

route POST "/clear" public => clear

fn main() { db.exec("CREATE TABLE items (name TEXT)") }

fn clear(req: Request) -> Html {
    db.exec("DELETE FROM items")
    return html("<p>Done</p>")
}
~~~

### B013

**Something is declared and never used.** [CWE-250](https://cwe.mitre.org/data/definitions/250.html), [CWE-272](https://cwe.mitre.org/data/definitions/272.html)

What a program may do and does not need only helps an attacker.

**Fix:** Remove it from needs. If the program was meant to use it, the code that does is missing.

Wrong:

~~~rust
module hello
needs db, exec("git")
fn main() { print("hello") }
~~~

Right:

~~~rust
module hello
fn main() { print("hello") }
~~~

### B014

**Nobody approved the rules in the Doomfile.** [CWE-284](https://cwe.mitre.org/data/definitions/284.html), [CWE-269](https://cwe.mitre.org/data/definitions/269.html)

The Doomfile says what the program may do. A person signed these rules, and they were changed since, or the person who must sign them did not.

**Fix:** If you changed \[grants\], \[dependencies\], \[limits\] or \[trust\], change them back, or ask the person who holds the key to look at the new rules and run doom approve. Do not sign them yourself and do not delete the approval.

### B015

**A dependency is not the one that was added.** [CWE-494](https://cwe.mitre.org/data/definitions/494.html), [CWE-829](https://cwe.mitre.org/data/definitions/829.html)

The Doomfile pins the text of every module that somebody else wrote. The file here has another text, so nobody has looked at what would be built.

**Fix:** Undo the change. To use a new version, look at it, and then run doom add with --replace, which pins the new text and keeps what the dependency may do.

### B020

**Text that acts as code is put together while the program runs.** [CWE-89](https://cwe.mitre.org/data/definitions/89.html), [CWE-78](https://cwe.mitre.org/data/definitions/78.html), [CWE-94](https://cwe.mitre.org/data/definitions/94.html), [CWE-601](https://cwe.mitre.org/data/definitions/601.html)

A SQL statement, a page, a program name or the server of a request must be readable in the source. If it is joined from pieces, somebody who controls one piece controls what runs. This is how SQL injection happens.

**Fix:** Write the whole text as one string at the call and put values in braces: \{name\}. In SQL each value is then sent apart from the statement.

Wrong:

~~~rust
module find
needs db
fn main() {
    let name = input("name")
    db.exec("CREATE TABLE people (name TEXT)")
    print(len(db.query("SELECT name FROM people WHERE name = '" + name + "'")))
}
~~~

Right:

~~~rust
module find
needs db
fn main() {
    let name = input("name")
    db.exec("CREATE TABLE people (name TEXT)")
    print(len(db.query("SELECT name FROM people WHERE name = {name}")))
}
~~~

### B021

**A value stands where it cannot be made safe.** [CWE-79](https://cwe.mitre.org/data/definitions/79.html), [CWE-89](https://cwe.mitre.org/data/definitions/89.html), [CWE-116](https://cwe.mitre.org/data/definitions/116.html)

In a script, a style, an event handler or an attribute without quotes, and inside a longer quoted text in SQL, no way of escaping is safe for every value. This is how cross-site scripting happens. The same goes for a page or script that file() would send or upload.save() would store as it is, for letters in the form of time.format that stand for nothing, for a status that json.answer does not give, and for the form of the log-in inside of another form, a select, a button and the like, where somebody else could get what is typed into it.

**Fix:** Put the value between tags or in a quoted attribute. In SQL, use the value alone, or join it before: let pattern = "%\{word\}%". A pattern of expect must say which characters it allows: no . and no \[^a\], and ranges of letters or digits only. file() sends pictures and other files that a browser does not run, and upload.save() stores those whose first bytes say what they are; make a page with html(). The form of the log-in goes between tags such as &lt;main&gt;. A date is written with YYYY, MM, MMM, DD, ddd, hh, mm and ss, and with M and d for numbers without a zero in front.

Wrong:

~~~rust
module page
fn main() {
    let name = input("name")
    respond(html("<script>greet('{name}')</script>"))
}
~~~

Right:

~~~rust
module page
fn main() {
    let name = input("name")
    respond(html("<p title='{name}'>Hello {name}</p>"))
}
~~~

### B022

**Text from outside can become a command.** [CWE-78](https://cwe.mitre.org/data/definitions/78.html), [CWE-77](https://cwe.mitre.org/data/definitions/77.html)

A shell or an interpreter runs the text it is given. Whoever writes the text then runs commands on this computer.

**Fix:** Call the program you need directly, with each argument as one item of the list. For an interpreter, keep the script constant and give it no text from outside, not even after expect. A number from int is fine.

Wrong:

~~~rust
module count
needs exec("sh")
fn main() { print(exec("sh", ["-c", "wc -l notes.txt"])) }
~~~

Right:

~~~rust
module count
needs exec("wc")
fn main() { print(exec("wc", ["-l", "notes.txt"])) }
~~~

### B030

**A secret would leave the program.** [CWE-200](https://cwe.mitre.org/data/definitions/200.html), [CWE-312](https://cwe.mitre.org/data/definitions/312.html), [CWE-532](https://cwe.mitre.org/data/definitions/532.html)

A password, a key or a token is on its way into a page, a file, a database, another program or the network, where others can read it.

**Fix:** Leave it out. To recognise something later, store hmac(key, value) instead, and a password as password.hash(password). For a key that another service needs, declare it in needs: net("https://api.example.com") with a key, and the runtime adds it.

Wrong:

~~~rust
module debug
needs secrets("API_KEY")
fn main() {
    let key = secret("API_KEY")
    respond("using key {key}")
}
~~~

Right:

~~~rust
module debug
needs secrets("API_KEY")
fn main() {
    let key = secret("API_KEY")
    let mark = hmac(key, input("message"))
    respond("the mark of this message is {mark}")
}
~~~

### B031

**Text from outside chooses a server, or who gets a mail.** [CWE-918](https://cwe.mitre.org/data/definitions/918.html)

Whoever chooses the address can make this program send data to their own server, or reach a server that only this computer can reach. Whoever chooses who gets a mail can write to anybody in your name.

**Fix:** Name the server in the call and in needs. If there are several, compare the text and call each by its name. Send mail to the person who is signed in, or to an address that passed expect(). For one from a visitor there is account.invite(address).

Wrong:

~~~rust
module notify
needs net("a.example.com", "b.example.com")
fn main() { net.send(input("server"), "done") }
~~~

Right:

~~~rust
module notify
needs net("a.example.com", "b.example.com")
fn main() {
    if input("server") == "a" {
        net.send("a.example.com", "done")
    } else {
        net.send("b.example.com", "done")
    }
}
~~~

### B032

**The key of hmac is not a secret.** [CWE-321](https://cwe.mitre.org/data/definitions/321.html)

A check code proves who made it only if nobody else knows the key.

**Fix:** Take the key from secret(name) and declare it with needs secrets(...). Whoever runs the program sets it as DOOM\_SECRET\_&lt;NAME&gt;.

Wrong:

~~~rust
module sign
fn main() { print(hmac("my key", input("message"))) }
~~~

Right:

~~~rust
module sign
needs secrets("SIGNING_KEY")
fn main() { print(hmac(secret("SIGNING_KEY"), input("message"))) }
~~~

### B033

**A key or password is written in the source.** [CWE-798](https://cwe.mitre.org/data/definitions/798.html), [CWE-259](https://cwe.mitre.org/data/definitions/259.html), [CWE-321](https://cwe.mitre.org/data/definitions/321.html)

Everyone who can read the source or the built program can use it, also years later in an old copy.

**Fix:** Read it with secret(name), declare it with needs secrets(...), and set DOOM\_SECRET\_&lt;NAME&gt; where the program runs. A real key that was already in a file counts as stolen: replace it. If this is no secret, give the variable a name that does not say so.

Wrong:

~~~rust
module sync
needs db
fn main() {
    let db_password = "hunter2"
    print(len(db_password))
    db.exec("CREATE TABLE t (a TEXT)")
}
~~~

Right:

~~~rust
module sync
needs db, secrets("DB_PASSWORD")
fn main() {
    let db_password = secret("DB_PASSWORD")
    print(db_password != "")
    db.exec("CREATE TABLE t (a TEXT)")
}
~~~

### B034

**Hash is too fast for a password.** [CWE-916](https://cwe.mitre.org/data/definitions/916.html), [CWE-759](https://cwe.mitre.org/data/definitions/759.html)

Someone who gets hold of the stored values can try billions of passwords a second against them.

**Fix:** Store password.hash(password) and check with password.verify(password, stored). For a random token, store hmac(key, token).

Wrong:

~~~rust
module join
needs fs.write("data/")
fn main() { fs.write("data/account", hash(input("password"))) }
~~~

Right:

~~~rust
module join
needs fs.write("data/")
fn main() { fs.write("data/account", password.hash(input("password"))) }
~~~

### B035

**This could show or change what belongs to somebody else.** [CWE-639](https://cwe.mitre.org/data/definitions/639.html), [CWE-862](https://cwe.mitre.org/data/definitions/862.html), [CWE-285](https://cwe.mitre.org/data/definitions/285.html)

The query or file name takes something from the request, such as an id in the address, but not who is signed in. Anyone who changes the address would then reach the records of others. A text such as "\{user\}\{x\}" does not say who it is either: an with n behind it is ann too. The same code stops a mail with data of a person to somebody else.

**Fix:** Add the signed-in person to the condition: ... AND owner = \{user\}, where user is the second parameter of the handler. In a file name, put the person first. To join the name with something else, put a character between them that names do not have, as in "\{user\}:\{x\}", use hash(user), or give the query each value by itself. If everyone may see it, say so with the word shared on the route. Send a mail to user, or write personal.share(text) if the other one may see it.

Wrong:

~~~rust
module orders
needs db, http.serve("8080")

route GET "/orders/{id}" guard(person) => show

struct Order { item: Str }

fn main() { db.exec("CREATE TABLE orders (id TEXT PRIMARY KEY, owner TEXT, item TEXT)") }

fn person(req: Request) -> Option[Str] { return req.headers["x-user"] }

fn show(req: Request, user: Str) -> Html {
    let text = match req.path["id"] { some(text) => text, none => "" }
    match id.parse(text) {
        some(order) => {
            for found in db.query[Order]("SELECT item FROM orders WHERE id = {order}") {
                let item = found.item
                return html("<p>{item}</p>")
            }
        }
        none => {}
    }
    return html("<p>No such order</p>")
}
~~~

Right:

~~~rust
module orders
needs db, http.serve("8080")

route GET "/orders/{id}" guard(person) => show

struct Order { item: Str }

fn main() { db.exec("CREATE TABLE orders (id TEXT PRIMARY KEY, owner TEXT, item TEXT)") }

fn person(req: Request) -> Option[Str] { return req.headers["x-user"] }

fn show(req: Request, user: Str) -> Html {
    let text = match req.path["id"] { some(text) => text, none => "" }
    match id.parse(text) {
        some(order) => {
            for found in db.query[Order]("SELECT item FROM orders WHERE id = {order} AND owner = {user}") {
                let item = found.item
                return html("<p>{item}</p>")
            }
        }
        none => {}
    }
    return html("<p>No such order</p>")
}
~~~

### B036

**A secret decides what the program does.** [CWE-203](https://cwe.mitre.org/data/definitions/203.html), [CWE-208](https://cwe.mitre.org/data/definitions/208.html), [CWE-385](https://cwe.mitre.org/data/definitions/385.html)

A program that does one thing or another depending on a secret tells it to whoever watches, one question at a time: is it above 500, is it above 750, and so on. The same goes for choosing an entry of a list, for turning a secret into a number, for calculating with its length, and for functions such as text.split and list.sort, which take a value apart.

**Fix:** To compare a token, use secret.equals(given, secret("NAME")), which answers only whether the whole text is right. To check a password, use password.verify. Whether a secret is empty may be asked with == "".

Wrong:

~~~rust
module door
needs secrets("TOKEN")
fn main() {
    if input("token") == secret("TOKEN") { print("welcome") }
}
~~~

Right:

~~~rust
module door
needs secrets("TOKEN")
fn main() {
    if secret.equals(input("token"), secret("TOKEN")) { print("welcome") }
}
~~~

### B040

**The types do not fit.** [CWE-704](https://cwe.mitre.org/data/definitions/704.html)

The operation needs another type than it gets. Doom never converts a value on its own. A match on an enum that leaves out a variant is here too, because the program would not know what to do with it.

**Fix:** Convert it where you mean to: int(text), str(number), id.parse(text). Open an Option with option ?? value, with let name = option else \{ return \}, or with match. Give a match on an enum an arm for each variant.

Wrong:

~~~rust
module add
fn main() { print(input("n") + 1) }
~~~

Right:

~~~rust
module add
fn main() { print(int(input("n")) + 1) }
~~~

### B041

**Nobody looks at the answer.** [CWE-252](https://cwe.mitre.org/data/definitions/252.html), [CWE-287](https://cwe.mitre.org/data/definitions/287.html)

A function that answers yes or no says whether something is right or worked: password.verify, upload.save, mail.send, or one of yours. If the program goes on either way, every password is right.

**Fix:** Use the answer in an if, and do what needs a yes only inside it. If the answer of a function of yours does not matter, give it a name: let done = f(x).

Wrong:

~~~rust
module open
needs secrets("PASSWORD")

fn main() {
    let stored = password.hash(secret("PASSWORD"))
    password.verify(input("password"), some(stored))
    print("welcome")
}
~~~

Right:

~~~rust
module open
needs secrets("PASSWORD")

fn main() {
    let stored = password.hash(secret("PASSWORD"))
    if password.verify(input("password"), some(stored)) { print("welcome") }
}
~~~

### B042

**Records are numbered, and the number is used as a reference.** [CWE-639](https://cwe.mitre.org/data/definitions/639.html), [CWE-340](https://cwe.mitre.org/data/definitions/340.html)

Whoever sees order 17 knows that there are orders 16 and 18. If one check is missing somewhere, a short script can then read them all. A random reference cannot be guessed. It is a second protection: B035 is the first.

**Fix:** Make the key TEXT PRIMARY KEY, fill it with id.new(), give the field the type Id, and turn text from a visitor into an Id with id.parse(text). In a table that already has numbers, add a column with random ids and use that in links and forms.

Wrong:

~~~rust
module notes
needs db
fn main() {
    let text = input("text")
    db.exec("CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT)")
    db.exec("INSERT INTO notes (text) VALUES ({text})")
}
~~~

Right:

~~~rust
module notes
needs db
fn main() {
    let text = input("text")
    let id = id.new()
    db.exec("CREATE TABLE notes (id TEXT PRIMARY KEY, text TEXT)")
    db.exec("INSERT INTO notes (id, text) VALUES ({id}, {text})")
}
~~~

### B043

**A contract is broken every time.** [CWE-573](https://cwe.mitre.org/data/definitions/573.html), [CWE-628](https://cwe.mitre.org/data/definitions/628.html)

Whenever this call is reached, its arguments are ones that the function forbids with 'requires'. Or a condition of the program's own never holds where it stands: an 'ensures', an 'invariant', a 'check', or what a struct 'keeps'. The program would be stopped there with R042 or R043.

**Fix:** Look at the values in the message, or ask doom prove. Correct the call, or test the values with 'if' before it. If the contract says something else than you mean, correct the contract. To say that nothing leads to a place, write 'check false'. A test that has to be stopped takes its value from outside: int(input("11")).

Wrong:

~~~rust
module shop
fn price(count: Int) -> Int
    requires count > 0
{
    return count * 250
}
fn main() { print(price(0)) }
~~~

Right:

~~~rust
module shop
fn price(count: Int) -> Int
    requires count > 0 && count < 1000
{
    return count * 250
}
fn main() { print(price(1)) }
~~~

### B044

**A contract does something, or needs itself.**

A contract is a question about the parameters and the result. Its answer must depend on nothing else, and asking must change nothing. It also cannot call a function that calls the one it belongs to, and the promise of a struct cannot need another value of this struct, because the check would never end.

**Fix:** Use only comparisons, calculations, functions on values such as len, and your own functions that do nothing else. Read what comes from outside before the call, and pass it as a parameter.

Wrong:

~~~rust
module shop
fn price(count: Int) -> Int
    requires count < int(input("most"))
{
    return count * 250
}
fn main() { print(price(1)) }
~~~

Right:

~~~rust
module shop
fn price(count: Int, most: Int) -> Int
    requires count < most
{
    return count * 250
}
fn main() { print(price(1, int(input("most")))) }
~~~

### B045

**Something about a person would go to an AI model.** [CWE-359](https://cwe.mitre.org/data/definitions/359.html), [CWE-200](https://cwe.mitre.org/data/definitions/200.html)

The text comes from somebody who is signed in, or from the records that belong to them, and it is on its way to a model. Whoever runs the model can read and keep it, and the person may not expect that.

**Fix:** Ask without it: count, shorten or leave out what the model does not need. If the person agreed, or it is clear that the text goes there, say so with personal.share(text). doom review shows every such place to whoever approves the program.

Wrong:

~~~rust
module help
needs http.serve("8080"), net("https://ai.example.com")

route POST "/ask" guard(person) => ask

fn main() {}

fn person(req: Request) -> Option[Str] { return req.headers["x-user"] }

fn ask(req: Request, user: Str) -> Json {
    let question = personal.refuse(req.body)
    let reply = http.post("https://ai.example.com/ask", question)
    return json(reply.body)
}
~~~

Right:

~~~rust
module help
needs http.serve("8080"), net("https://ai.example.com")

route POST "/ask" guard(person) => ask

fn main() {}

fn person(req: Request) -> Option[Str] { return req.headers["x-user"] }

fn ask(req: Request, user: Str) -> Json {
    let question = personal.refuse(personal.share(req.body))
    let reply = http.post("https://ai.example.com/ask", question)
    return json(reply.body)
}
~~~

### B046

**A statement does not fit the tables.**

The database would refuse this statement, or give something that the struct cannot hold, each time and in front of a visitor. Doom knows the tables from the migrations of the program, or else from its CREATE TABLE and ALTER TABLE statements, and prepares every statement against them. doom check refuses such a program. doom build only warns, because the machine refuses the statement as well.

**Fix:** Correct the name or the number of columns. Give the struct one field for each selected column, in this order, with the type that the table declares. If the table is new, add a migration for it. If another program makes it, give a database that has it: doom check --db app.sqlite.

Wrong:

~~~rust
module shop
needs db
struct Customer { id: Id, name: Str }
migrate "001 customers" {
    db.exec("CREATE TABLE customers (id TEXT PRIMARY KEY, name TEXT NOT NULL)")
}
fn main() {
    for c in db.query[Customer]("SELECT id, nmae FROM customers") { print(c.name) }
}
~~~

Right:

~~~rust
module shop
needs db
struct Customer { id: Id, name: Str }
migrate "001 customers" {
    db.exec("CREATE TABLE customers (id TEXT PRIMARY KEY, name TEXT NOT NULL)")
}
fn main() {
    for c in db.query[Customer]("SELECT id, name FROM customers") { print(c.name) }
}
~~~

## Judgment failures

The judge refused an artifact before its first instruction. Exit code 2.

### J001

**The artifact is malformed.**

The file is not an artifact, or it has parts that no compiler writes.

**Fix:** Build the program again from its source.

### J002

**The artifact was changed after it was built.** [CWE-345](https://cwe.mitre.org/data/definitions/345.html), [CWE-354](https://cwe.mitre.org/data/definitions/354.html)

The contents do not match the seal: the file was edited or damaged.

**Fix:** Do not run it. Get it again from where it was built, or build it again.

### J003

**Nobody you trust signed the artifact.** [CWE-347](https://cwe.mitre.org/data/definitions/347.html)

The signature is missing, wrong or made with another key, or the rules about trust cannot be applied.

**Fix:** Sign the build with --sign and a key that the Doomfile or --trust names. Do not remove the rule to make it pass.

### J004

**The bytecode has an illegal instruction.**

An instruction, a constant or a call is one that the compiler never writes.

**Fix:** Do not run it. Build the program again from its source.

### J005

**The bytecode would corrupt its stack.**

The instructions take values that are not there, or run past their end.

**Fix:** Do not run it. Build the program again from its source.

### J006

**The bytecode does more than it declares.** [CWE-250](https://cwe.mitre.org/data/definitions/250.html)

It uses a capability that is not in the manifest of its module.

**Fix:** Do not run it. Build the program again from its source.

### J007

**The artifact is for another version of Doom.**

It needs protections that this version does not have, or it is not an artifact.

**Fix:** Use a newer version of Doom.

### J008

**The artifact needs more than the policy allows.** [CWE-250](https://cwe.mitre.org/data/definitions/250.html)

The --policy file does not grant everything the program declares.

**Fix:** Reduce what the program needs, or ask whoever owns the policy.

### J009

**The artifact has a known flaw.** [CWE-798](https://cwe.mitre.org/data/definitions/798.html), [CWE-78](https://cwe.mitre.org/data/definitions/78.html), [CWE-250](https://cwe.mitre.org/data/definitions/250.html)

It holds a key, may start a shell, or may do something that nothing in it uses. This compiler would not have built it.

**Fix:** Build the program with this version of Doom and correct what it reports.

### J010

**Nobody approved the rules in the Doomfile or Deployfile.** [CWE-284](https://cwe.mitre.org/data/definitions/284.html), [CWE-269](https://cwe.mitre.org/data/definitions/269.html)

The rules that decide what may run here were changed after a person signed them, or were never signed by the person who must.

**Fix:** Ask the person who holds the key to look at the rules and run doom approve, or restore the approved file.

### J011

**This server has not deployed the program as it is.** [CWE-345](https://cwe.mitre.org/data/definitions/345.html), [CWE-494](https://cwe.mitre.org/data/definitions/494.html)

A server runs only programs that it built from their source itself, with the rules that are in its Deployfile now. The rules changed, the program came another way, or it is not what its source gives.

**Fix:** Run doom deploy with the package again. If the package itself is refused, build it with doom pack from the source.

### J012

**The program does not fit this server.** [CWE-1188](https://cwe.mitre.org/data/definitions/1188.html), [CWE-552](https://cwe.mitre.org/data/definitions/552.html)

A secret, a table or a column is missing, a table numbers its records, or the program could read or change what protects the server: its rules, keys, log or database file.

**Fix:** Set the secret, correct the query, or move these files out of the directories that the program may use.

## Stops at run time

The program was *doomed*: nothing more was executed. A web server stops only the one request, and goes on. Exit code 3.

### R001

**A number became too large.** [CWE-190](https://cwe.mitre.org/data/definitions/190.html)

The result does not fit into 64 bits. Doom stops instead of going on with a wrong number.

**Fix:** Check the size of numbers from outside before calculating with them.

### R002

**There is no such item.** [CWE-125](https://cwe.mitre.org/data/definitions/125.html), [CWE-129](https://cwe.mitre.org/data/definitions/129.html)

The program asked for an item before the start or after the end of a list or string, or for a slice that begins after it ends.

**Fix:** Compare with len(list) first, or visit the items with for.

### R003

**Division by zero.** [CWE-369](https://cwe.mitre.org/data/definitions/369.html)

The divisor was 0.

**Fix:** Compare the divisor with 0 first.

### R004

**A value has the wrong type.** [CWE-704](https://cwe.mitre.org/data/definitions/704.html)

A value from outside, such as a cell of a database, does not have the type the program states.

**Fix:** Correct the type in the struct. Use Option for a column that can be NULL.

### R005

**A variable has no value.** [CWE-457](https://cwe.mitre.org/data/definitions/457.html)

The bytecode reads a variable that was never set. The compiler does not write such code.

**Fix:** Build the program again from its source.

### R010

**The program took too many steps.** [CWE-400](https://cwe.mitre.org/data/definitions/400.html), [CWE-835](https://cwe.mitre.org/data/definitions/835.html)

It used up its budget, so an endless loop or a very large input cannot keep the computer busy.

**Fix:** Look for a loop that does not end. If the work is really that large, raise --fuel or the limit in the Doomfile.

### R011

**Functions call each other too deeply.** [CWE-674](https://cwe.mitre.org/data/definitions/674.html)

A function calls itself without an end, or too often.

**Fix:** Check what ends the recursion, or use a loop.

### R012

**A value is too large.** [CWE-770](https://cwe.mitre.org/data/definitions/770.html), [CWE-400](https://cwe.mitre.org/data/definitions/400.html)

A string, a list or a file is over its limit, or all values together are.

**Fix:** Read or build less at once, for example with LIMIT in a query, or a large file with fs.lines.

### R020

**The program may not do that.** [CWE-250](https://cwe.mitre.org/data/definitions/250.html), [CWE-918](https://cwe.mitre.org/data/definitions/918.html)

The capability was not granted, or not for this resource. The same code stops a request to a private address, a change during a GET request or by a tool that only reads, and a redirect to another server.

**Fix:** Compare the call with needs and with \[grants\] in the Doomfile. Do not widen them without asking whoever deploys the program.

### R021

**The path leads out of its directory.** [CWE-22](https://cwe.mitre.org/data/definitions/22.html), [CWE-59](https://cwe.mitre.org/data/definitions/59.html)

Parts such as .. or a link would lead to a file that was not granted.

**Fix:** Use only a name that you checked, for example with expect(name, "\[a-z0-9-\]+").

### R030

**A secret would have left the program.** [CWE-200](https://cwe.mitre.org/data/definitions/200.html), [CWE-532](https://cwe.mitre.org/data/definitions/532.html)

A value that contains a secret reached a page, a file, a database, a program or the network.

**Fix:** See B030.

### R031

**Text that is not constant would have run as code.** [CWE-89](https://cwe.mitre.org/data/definitions/89.html), [CWE-78](https://cwe.mitre.org/data/definitions/78.html), [CWE-94](https://cwe.mitre.org/data/definitions/94.html)

A statement or page was put together while the program ran, or an interpreter got text from outside.

**Fix:** See B020 and B022.

### R032

**Text from outside chose a server, or who gets a mail.** [CWE-918](https://cwe.mitre.org/data/definitions/918.html)

The address of a request or of a mail came from outside.

**Fix:** See B031.

### R033

**An argument from outside looks like an option.** [CWE-88](https://cwe.mitre.org/data/definitions/88.html)

Text that begins with - can switch a program to do something else.

**Fix:** Put a fixed text in front, such as "./\{name\}", or give an option and its value as two items: \["--name", name\].

### R034

**A value stood where HTML is not safe.** [CWE-79](https://cwe.mitre.org/data/definitions/79.html)

The page has a value in a place where it could run as code. Or the page around the form of the log-in does not have it at a place where it stays whole.

**Fix:** See B021.

### R035

**The key of hmac was not a secret.** [CWE-321](https://cwe.mitre.org/data/definitions/321.html)

Anyone could make the same check code.

**Fix:** See B032.

### R036

**A password was hashed too fast.** [CWE-916](https://cwe.mitre.org/data/definitions/916.html)

hash does not protect a password.

**Fix:** See B034.

### R037

**This could have shown what belongs to somebody else.** [CWE-639](https://cwe.mitre.org/data/definitions/639.html), [CWE-22](https://cwe.mitre.org/data/definitions/22.html)

A query or file name used the request but not who is signed in. Or the name of the file could have led to the folder of somebody else: a person's name with a separator in it, an empty part, a part such as . or .., or other letters than those on the disk. Or the name was joined with something else to a text that somebody else could get too: with "\{user\}-\{id\}", ann-b with 1 is ann with b-1. Or a mail with data of the person who is signed in went to somebody else.

**Fix:** See B035. Where people have names that cannot be folders, use hash(user) as the name of the folder. In a joined text, use hash(user) or a character that no name has, or compare each value by itself.

### R038

**A secret was about to decide what the program does.** [CWE-203](https://cwe.mitre.org/data/definitions/203.html), [CWE-208](https://cwe.mitre.org/data/definitions/208.html), [CWE-385](https://cwe.mitre.org/data/definitions/385.html)

The program asked something about a secret and would have done one thing or another. Whoever watches would learn the answer.

**Fix:** See B036.

### R040

**A value did not pass its check.** [CWE-20](https://cwe.mitre.org/data/definitions/20.html)

Text from outside does not have the form that expect, int or json.parse asks for, text.split or text.replace was to look for an empty text, a new password is too short, a moment is not in the years 1 to 9999, or a file from a visitor is not what its new name says.

**Fix:** This is the protection at work. If good text is refused, correct the pattern or type. Where the program should go on, json.read, text.decimal and time.parse give none instead. Ask upload.kind before upload.save.

### R041

**The number of a record was used as a reference.** [CWE-639](https://cwe.mitre.org/data/definitions/639.html), [CWE-340](https://cwe.mitre.org/data/definitions/340.html)

A number that a table uses as its key was on its way into a link, a form, a redirect or a JSON answer, or a visitor asked for a record by such a number. The database told the runtime that the column is a key.

**Fix:** See B042.

### R042

**A function was called in a way that its contract forbids.** [CWE-573](https://cwe.mitre.org/data/definitions/573.html), [CWE-628](https://cwe.mitre.org/data/definitions/628.html)

A condition that the function states with 'requires' did not hold for these arguments. The function did not begin.

**Fix:** Test the values before the call. doom prove lists each 'requires', and says which ones cannot be broken.

### R043

**A function did not keep its contract.** [CWE-682](https://cwe.mitre.org/data/definitions/682.html)

A condition that the program states about itself did not hold: an 'ensures' when a function returned, an 'invariant' or 'decreases' of a loop, a 'check', or what a struct 'keeps', for a value that was just made or came from the database. Nothing after it was executed, and no result of the function reached anybody.

**Fix:** Run doom prove: it lists each condition, and shows values with which one breaks. Correct the code, or the condition if it promises too much.

### R044

**Something about a person would have gone to an AI model.** [CWE-359](https://cwe.mitre.org/data/definitions/359.html), [CWE-200](https://cwe.mitre.org/data/definitions/200.html)

The question held something about somebody who is signed in, and nothing in the program says that it may leave.

**Fix:** See B045.

### R046

**The migrations do not fit what ran on this database.**

Every migration runs once for a database, and the runtime keeps a record of it. What ran must be the beginning of what the program has, with the same text. The database was not touched.

**Fix:** Never change, remove or reorder a migration that ran somewhere: put it back and write a new one below the last. doom db status --db FILE lists what ran. For a database with nothing but tests in it, delete the file.

### R050

**Something outside the program failed.**

The database refused the statement, a file or program could not be used, a server did not answer, a mail was not taken, or a secret was not set.

**Fix:** Read the message and the line below it. A secret NAME is set as DOOM\_SECRET\_NAME in the environment. A folder of fs.write has to be there already, because Doom makes none. Where the program should go on without a server, use http.try\_get or http.try\_post.

### R099

**Doom itself failed.**

This is an error in Doom, not in the program. It stopped so that nothing unsafe could follow.

**Fix:** Please report it with the smallest program that shows it.
