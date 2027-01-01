//! What each code means and what to do about it, for people and for programs that write programs.
//!
//! These texts are constant. Text that comes from a source file is only ever in the message of a finding,
//! so whoever reads a finding can tell advice from what somebody else wrote.

use serde_json::{json, Value};

pub(crate) struct Entry {
    pub code: &'static str,
    pub title: &'static str,
    /// The numbers of the Common Weakness Enumeration, if the code stands for known flaws.
    pub cwe: &'static [u16],
    pub why: &'static str,
    pub fix: &'static str,
    /// A program with this error and the same program without it.
    pub example: Option<(&'static str, &'static str)>,
}

const fn entry(
    code: &'static str,
    title: &'static str,
    cwe: &'static [u16],
    why: &'static str,
    fix: &'static str,
) -> Entry {
    Entry { code, title, cwe, why, fix, example: None }
}

impl Entry {
    const fn example(self, wrong: &'static str, right: &'static str) -> Entry {
        Entry { example: Some((wrong, right)), ..self }
    }

    pub fn json(&self) -> Value {
        let mut out = json!({
            "code": self.code,
            "title": self.title,
            "cwe": self.cwe.iter().map(|n| format!("CWE-{n}")).collect::<Vec<_>>(),
            "why": self.why,
            "fix": self.fix,
        });
        if let Some((wrong, right)) = self.example {
            out["example"] = json!({ "wrong": wrong, "right": right });
        }
        out
    }
}

/// The entry of a code, however it is written.
pub(crate) fn find(code: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.code.eq_ignore_ascii_case(code))
}

pub(crate) const ENTRIES: &[Entry] = &[
    entry(
        "B001",
        "the program or the Doomfile cannot be read",
        &[],
        "The text does not follow the grammar, names a capability that does not exist, or is larger than the machine allows. A route that does not say who may use it is also an error here, so that nobody opens a page to everyone by forgetting a word.",
        "Correct the place that the message names: it says what can stand there, and what Doom has for a form of another language. doom guide --short has a table of them. A route needs one of the words public, guard(function) or login. A job is written every \"10m\" => work or daily \"03:00\" => work, beside a route. A hole in a string holds a variable or a field, as in {user.name}.",
    )
    .example(
        r#"module shop
needs http.serve("8080")

route GET "/" => home

fn main() {}

fn home(req: Request) -> Html { return html("<h1>Shop</h1>") }
"#,
        r#"module shop
needs http.serve("8080")

route GET "/" public => home

fn main() {}

fn home(req: Request) -> Html { return html("<h1>Shop</h1>") }
"#,
    ),
    entry(
        "B002",
        "a variable may have no value",
        &[457],
        "The variable is not set on every path that leads to its use, or it was never declared.",
        "Give the variable a value with let before the branch, or in every branch.",
    )
    .example(
        r#"module price
fn main() {
    if input("size") == "large" { let price = 12 }
    print(price)
}
"#,
        r#"module price
fn main() {
    let price = 8
    if input("size") == "large" { price = 12 }
    print(price)
}
"#,
    ),
    entry(
        "B003",
        "this function cannot be called like that",
        &[],
        "No function has this name, it is private to another module, or it takes another number of arguments.",
        "Check the spelling and the arguments. A function of another module needs pub fn there, import here, and its module's name in the call: util.clean(x).",
    )
    .example(
        r#"module greet
fn main() { print(greeting("Ann")) }

fn greeting(name: Str, polite: Bool) -> Str { return "Hello {name}" }
"#,
        r#"module greet
fn main() { print(greeting("Ann", true)) }

fn greeting(name: Str, polite: Bool) -> Str { return "Hello {name}" }
"#,
    ),
    entry(
        "B004",
        "main or a test has the wrong form",
        &[],
        "A program starts at main, which takes nothing and returns nothing. A file named *_test.doom has no main. Each test_... answers Bool and may take Int, Bool, Str or lists of these, for which many values are tried; r020_... takes nothing and must be stopped with R020.",
        "Add fn main() { ... } to the entry file. Read what the program needs with input(name). In a file with tests, write fn test_something() -> Bool.",
    )
    .example(
        "module hello\nfn main(name: Str) { print(name) }\n",
        "module hello\nfn main() { print(input(\"name\")) }\n",
    ),
    entry(
        "B005",
        "a name is used twice",
        &[],
        "Two things have the same name, or a name hides something built in or imported, an enum or a constant. Which one is meant would depend on the reader. The same goes for two routes that one request could match. A job that stands there twice would run twice.",
        "Rename one of them.",
    )
    .example(
        "module twice\nfn main() { print(size()) }\nfn size() -> Int { return 1 }\nfn size() -> Int { return 2 }\n",
        "module twice\nfn main() { print(size()) }\nfn size() -> Int { return 1 }\nfn large_size() -> Int { return 2 }\n",
    ),
    entry(
        "B010",
        "the module does not declare what it does",
        &[250],
        "Files, databases, networks, programs and secrets are out of reach until the module asks for them, so that a reader sees at the top what the code can do, and a library cannot do more than it says.",
        "Add the capability to needs at the top of this module, with the smallest resource that is enough. If a Doomfile refuses it, that is a decision of whoever deploys the program: do not widen [grants] without asking them.",
    )
    .example(
        "module setup\nfn main() { db.exec(\"CREATE TABLE notes (text TEXT)\") }\n",
        "module setup\nneeds db\nfn main() { db.exec(\"CREATE TABLE notes (text TEXT)\") }\n",
    ),
    entry(
        "B011",
        "the resource is not one that was declared",
        &[250],
        "The module declares the capability, but not for this host, path, program or secret.",
        "Correct the resource in the call, or add exactly this resource to needs. A path is relative and stays inside its directory.",
    )
    .example(
        "module report\nneeds fs.read(\"data/\")\nfn main() { print(fs.read(\"private/notes.txt\")) }\n",
        "module report\nneeds fs.read(\"data/\")\nfn main() { print(fs.read(\"data/notes.txt\")) }\n",
    ),
    entry(
        "B012",
        "a GET request, or a tool that only reads, changes something",
        &[352],
        "Browsers, search engines and link previews send GET requests on their own, and any other site can make a visitor's browser send one. In the same way an AI agent calls a tool that says 'reads' without asking anybody, and the guard of a tool runs for every list of the tools.",
        "Make the route a POST and send it from a form. If it only asks another server and changes nothing here, let it say aside. Leave out 'reads' if the tool changes something, and let the guard only look.",
    )
    .example(
        r#"module list
needs db, http.serve("8080")

route GET "/clear" public => clear

fn main() { db.exec("CREATE TABLE items (name TEXT)") }

fn clear(req: Request) -> Html {
    db.exec("DELETE FROM items")
    return html("<p>Done</p>")
}
"#,
        r#"module list
needs db, http.serve("8080")

route POST "/clear" public => clear

fn main() { db.exec("CREATE TABLE items (name TEXT)") }

fn clear(req: Request) -> Html {
    db.exec("DELETE FROM items")
    return html("<p>Done</p>")
}
"#,
    ),
    entry(
        "B013",
        "something is declared and never used",
        &[250, 272],
        "What a program may do and does not need only helps an attacker.",
        "Remove it from needs. If the program was meant to use it, the code that does is missing.",
    )
    .example(
        "module hello\nneeds db, exec(\"git\")\nfn main() { print(\"hello\") }\n",
        "module hello\nfn main() { print(\"hello\") }\n",
    ),
    entry(
        "B014",
        "nobody approved the rules in the Doomfile",
        &[284, 269],
        "The Doomfile says what the program may do. A person signed these rules, and they were changed since, or the person who must sign them did not.",
        "If you changed [grants], [dependencies], [limits] or [trust], change them back, or ask the person who holds the key to look at the new rules and run doom approve. Do not sign them yourself and do not delete the approval.",
    ),
    entry(
        "B015",
        "a dependency is not the one that was added",
        &[494, 829],
        "The Doomfile pins the text of every module that somebody else wrote. The file here has another text, so nobody has looked at what would be built.",
        "Undo the change. To use a new version, look at it, and then run doom add with --replace, which pins the new text and keeps what the dependency may do.",
    ),
    entry(
        "B020",
        "text that acts as code is put together while the program runs",
        &[89, 78, 94, 601],
        "A SQL statement, a page, a program name or the server of a request must be readable in the source. If it is joined from pieces, somebody who controls one piece controls what runs. This is how SQL injection happens.",
        "Write the whole text as one string at the call and put values in braces: {name}. In SQL each value is then sent apart from the statement.",
    )
    .example(
        r#"module find
needs db
fn main() {
    let name = input("name")
    db.exec("CREATE TABLE people (name TEXT)")
    print(len(db.query("SELECT name FROM people WHERE name = '" + name + "'")))
}
"#,
        r#"module find
needs db
fn main() {
    let name = input("name")
    db.exec("CREATE TABLE people (name TEXT)")
    print(len(db.query("SELECT name FROM people WHERE name = {name}")))
}
"#,
    ),
    entry(
        "B021",
        "a value stands where it cannot be made safe",
        &[79, 89, 116],
        "In a script, a style, an event handler or an attribute without quotes, and inside a longer quoted text in SQL, no way of escaping is safe for every value. This is how cross-site scripting happens. The same goes for a page or script that file() would send or upload.save() would store as it is, for letters in the form of time.format that stand for nothing, for a status that json.answer does not give, and for the form of the log-in inside of another form, a select, a button and the like, where somebody else could get what is typed into it.",
        "Put the value between tags or in a quoted attribute. In SQL, use the value alone, or join it before: let pattern = \"%{word}%\". A pattern of expect must say which characters it allows: no . and no [^a], and ranges of letters or digits only. file() sends pictures and other files that a browser does not run, and upload.save() stores those whose first bytes say what they are; make a page with html(). The form of the log-in goes between tags such as <main>. A date is written with YYYY, MM, MMM, DD, ddd, hh, mm and ss, and with M and d for numbers without a zero in front.",
    )
    .example(
        r#"module page
fn main() {
    let name = input("name")
    respond(html("<script>greet('{name}')</script>"))
}
"#,
        r#"module page
fn main() {
    let name = input("name")
    respond(html("<p title='{name}'>Hello {name}</p>"))
}
"#,
    ),
    entry(
        "B022",
        "text from outside can become a command",
        &[78, 77],
        "A shell or an interpreter runs the text it is given. Whoever writes the text then runs commands on this computer.",
        "Call the program you need directly, with each argument as one item of the list. For an interpreter, keep the script constant and give it no text from outside, not even after expect. A number from int is fine.",
    )
    .example(
        r#"module count
needs exec("sh")
fn main() { print(exec("sh", ["-c", "wc -l notes.txt"])) }
"#,
        r#"module count
needs exec("wc")
fn main() { print(exec("wc", ["-l", "notes.txt"])) }
"#,
    ),
    entry(
        "B030",
        "a secret would leave the program",
        &[200, 312, 532],
        "A password, a key or a token is on its way into a page, a file, a database, another program or the network, where others can read it.",
        "Leave it out. To recognise something later, store hmac(key, value) instead, and a password as password.hash(password). For a key that another service needs, declare it in needs: net(\"https://api.example.com\") with a key, and the runtime adds it.",
    )
    .example(
        r#"module debug
needs secrets("API_KEY")
fn main() {
    let key = secret("API_KEY")
    respond("using key {key}")
}
"#,
        r#"module debug
needs secrets("API_KEY")
fn main() {
    let key = secret("API_KEY")
    let mark = hmac(key, input("message"))
    respond("the mark of this message is {mark}")
}
"#,
    ),
    entry(
        "B031",
        "text from outside chooses a server, or who gets a mail",
        &[918],
        "Whoever chooses the address can make this program send data to their own server, or reach a server that only this computer can reach. Whoever chooses who gets a mail can write to anybody in your name.",
        "Name the server in the call and in needs. If there are several, compare the text and call each by its name. Send mail to the person who is signed in, or to an address that passed expect(). For one from a visitor there is account.invite(address).",
    )
    .example(
        r#"module notify
needs net("a.example.com", "b.example.com")
fn main() { net.send(input("server"), "done") }
"#,
        r#"module notify
needs net("a.example.com", "b.example.com")
fn main() {
    if input("server") == "a" {
        net.send("a.example.com", "done")
    } else {
        net.send("b.example.com", "done")
    }
}
"#,
    ),
    entry(
        "B032",
        "the key of hmac is not a secret",
        &[321],
        "A check code proves who made it only if nobody else knows the key.",
        "Take the key from secret(name) and declare it with needs secrets(...). Whoever runs the program sets it as DOOM_SECRET_<NAME>.",
    )
    .example(
        "module sign\nfn main() { print(hmac(\"my key\", input(\"message\"))) }\n",
        "module sign\nneeds secrets(\"SIGNING_KEY\")\nfn main() { print(hmac(secret(\"SIGNING_KEY\"), input(\"message\"))) }\n",
    ),
    entry(
        "B033",
        "a key or password is written in the source",
        &[798, 259, 321],
        "Everyone who can read the source or the built program can use it, also years later in an old copy.",
        "Read it with secret(name), declare it with needs secrets(...), and set DOOM_SECRET_<NAME> where the program runs. A real key that was already in a file counts as stolen: replace it. If this is no secret, give the variable a name that does not say so.",
    )
    .example(
        r#"module sync
needs db
fn main() {
    let db_password = "hunter2"
    print(len(db_password))
    db.exec("CREATE TABLE t (a TEXT)")
}
"#,
        r#"module sync
needs db, secrets("DB_PASSWORD")
fn main() {
    let db_password = secret("DB_PASSWORD")
    print(db_password != "")
    db.exec("CREATE TABLE t (a TEXT)")
}
"#,
    ),
    entry(
        "B034",
        "hash is too fast for a password",
        &[916, 759],
        "Someone who gets hold of the stored values can try billions of passwords a second against them.",
        "Store password.hash(password) and check with password.verify(password, stored). For a random token, store hmac(key, token).",
    )
    .example(
        "module join\nneeds fs.write(\"data/\")\nfn main() { fs.write(\"data/account\", hash(input(\"password\"))) }\n",
        "module join\nneeds fs.write(\"data/\")\nfn main() { fs.write(\"data/account\", password.hash(input(\"password\"))) }\n",
    ),
    entry(
        "B035",
        "this could show or change what belongs to somebody else",
        &[639, 862, 285],
        "The query or file name takes something from the request, such as an id in the address, but not who is signed in. Anyone who changes the address would then reach the records of others. A text such as \"{user}{x}\" does not say who it is either: an with n behind it is ann too. The same code stops a mail with data of a person to somebody else.",
        "Add the signed-in person to the condition: ... AND owner = {user}, where user is the second parameter of the handler. In a file name, put the person first. To join the name with something else, put a character between them that names do not have, as in \"{user}:{x}\", use hash(user), or give the query each value by itself. If everyone may see it, say so with the word shared on the route. Send a mail to user, or write personal.share(text) if the other one may see it.",
    )
    .example(
        r#"module orders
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
"#,
        r#"module orders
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
"#,
    ),
    entry(
        "B036",
        "a secret decides what the program does",
        &[203, 208, 385],
        "A program that does one thing or another depending on a secret tells it to whoever watches, one question at a time: is it above 500, is it above 750, and so on. The same goes for choosing an entry of a list, for turning a secret into a number, for calculating with its length, and for functions such as text.split and list.sort, which take a value apart.",
        "To compare a token, use secret.equals(given, secret(\"NAME\")), which answers only whether the whole text is right. To check a password, use password.verify. Whether a secret is empty may be asked with == \"\".",
    )
    .example(
        r#"module door
needs secrets("TOKEN")
fn main() {
    if input("token") == secret("TOKEN") { print("welcome") }
}
"#,
        r#"module door
needs secrets("TOKEN")
fn main() {
    if secret.equals(input("token"), secret("TOKEN")) { print("welcome") }
}
"#,
    ),
    entry(
        "B040",
        "the types do not fit",
        &[704],
        "The operation needs another type than it gets. Doom never converts a value on its own. A match on an enum that leaves out a variant is here too, because the program would not know what to do with it.",
        "Convert it where you mean to: int(text), str(number), id.parse(text). Open an Option with option ?? value, with let name = option else { return }, or with match. Give a match on an enum an arm for each variant.",
    )
    .example(
        "module add\nfn main() { print(input(\"n\") + 1) }\n",
        "module add\nfn main() { print(int(input(\"n\")) + 1) }\n",
    ),
    entry(
        "B041",
        "nobody looks at the answer",
        &[252, 287],
        "A function that answers yes or no says whether something is right or worked: password.verify, upload.save, mail.send, or one of yours. If the program goes on either way, every password is right.",
        "Use the answer in an if, and do what needs a yes only inside it. If the answer of a function of yours does not matter, give it a name: let done = f(x).",
    )
    .example(
        r#"module open
needs secrets("PASSWORD")

fn main() {
    let stored = password.hash(secret("PASSWORD"))
    password.verify(input("password"), some(stored))
    print("welcome")
}
"#,
        r#"module open
needs secrets("PASSWORD")

fn main() {
    let stored = password.hash(secret("PASSWORD"))
    if password.verify(input("password"), some(stored)) { print("welcome") }
}
"#,
    ),
    entry(
        "B042",
        "records are numbered, and the number is used as a reference",
        &[639, 340],
        "Whoever sees order 17 knows that there are orders 16 and 18. If one check is missing somewhere, a short script can then read them all. A random reference cannot be guessed. It is a second protection: B035 is the first.",
        "Make the key TEXT PRIMARY KEY, fill it with id.new(), give the field the type Id, and turn text from a visitor into an Id with id.parse(text). In a table that already has numbers, add a column with random ids and use that in links and forms.",
    )
    .example(
        r#"module notes
needs db
fn main() {
    let text = input("text")
    db.exec("CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT)")
    db.exec("INSERT INTO notes (text) VALUES ({text})")
}
"#,
        r#"module notes
needs db
fn main() {
    let text = input("text")
    let id = id.new()
    db.exec("CREATE TABLE notes (id TEXT PRIMARY KEY, text TEXT)")
    db.exec("INSERT INTO notes (id, text) VALUES ({id}, {text})")
}
"#,
    ),
    entry(
        "B043",
        "a contract is broken every time",
        &[573, 628],
        "Whenever this call is reached, its arguments are ones that the function forbids with 'requires'. Or a condition of the program's own never holds where it stands: an 'ensures', an 'invariant', a 'check', or what a struct 'keeps'. The program would be stopped there with R042 or R043.",
        "Look at the values in the message, or ask doom prove. Correct the call, or test the values with 'if' before it. If the contract says something else than you mean, correct the contract. To say that nothing leads to a place, write 'check false'. A test that has to be stopped takes its value from outside: int(input(\"11\")).",
    )
    .example(
        r#"module shop
fn price(count: Int) -> Int
    requires count > 0
{
    return count * 250
}
fn main() { print(price(0)) }
"#,
        r#"module shop
fn price(count: Int) -> Int
    requires count > 0 && count < 1000
{
    return count * 250
}
fn main() { print(price(1)) }
"#,
    ),
    entry(
        "B044",
        "a contract does something, or needs itself",
        &[],
        "A contract is a question about the parameters and the result. Its answer must depend on nothing else, and asking must change nothing. It also cannot call a function that calls the one it belongs to, and the promise of a struct cannot need another value of this struct, because the check would never end.",
        "Use only comparisons, calculations, functions on values such as len, and your own functions that do nothing else. Read what comes from outside before the call, and pass it as a parameter.",
    )
    .example(
        r#"module shop
fn price(count: Int) -> Int
    requires count < int(input("most"))
{
    return count * 250
}
fn main() { print(price(1)) }
"#,
        r#"module shop
fn price(count: Int, most: Int) -> Int
    requires count < most
{
    return count * 250
}
fn main() { print(price(1, int(input("most")))) }
"#,
    ),
    entry(
        "B045",
        "something about a person would go to an AI model",
        &[359, 200],
        "The text comes from somebody who is signed in, or from the records that belong to them, and it is on its way to a model. Whoever runs the model can read and keep it, and the person may not expect that.",
        "Ask without it: count, shorten or leave out what the model does not need. If the person agreed, or it is clear that the text goes there, say so with personal.share(text). doom review shows every such place to whoever approves the program.",
    )
    .example(
        r#"module help
needs http.serve("8080"), net("https://ai.example.com")

route POST "/ask" guard(person) => ask

fn main() {}

fn person(req: Request) -> Option[Str] { return req.headers["x-user"] }

fn ask(req: Request, user: Str) -> Json {
    let question = personal.refuse(req.body)
    let reply = http.post("https://ai.example.com/ask", question)
    return json(reply.body)
}
"#,
        r#"module help
needs http.serve("8080"), net("https://ai.example.com")

route POST "/ask" guard(person) => ask

fn main() {}

fn person(req: Request) -> Option[Str] { return req.headers["x-user"] }

fn ask(req: Request, user: Str) -> Json {
    let question = personal.refuse(personal.share(req.body))
    let reply = http.post("https://ai.example.com/ask", question)
    return json(reply.body)
}
"#,
    ),
    entry(
        "B046",
        "a statement does not fit the tables",
        &[],
        "The database would refuse this statement, or give something that the struct cannot hold, each time and in front of a visitor. Doom knows the tables from the migrations of the program, or else from its CREATE TABLE and ALTER TABLE statements, and prepares every statement against them. doom check refuses such a program. doom build only warns, because the machine refuses the statement as well.",
        "Correct the name or the number of columns. Give the struct one field for each selected column, in this order, with the type that the table declares. If the table is new, add a migration for it. If another program makes it, give a database that has it: doom check --db app.sqlite.",
    )
    .example(
        r#"module shop
needs db
struct Customer { id: Id, name: Str }
migrate "001 customers" {
    db.exec("CREATE TABLE customers (id TEXT PRIMARY KEY, name TEXT NOT NULL)")
}
fn main() {
    for c in db.query[Customer]("SELECT id, nmae FROM customers") { print(c.name) }
}
"#,
        r#"module shop
needs db
struct Customer { id: Id, name: Str }
migrate "001 customers" {
    db.exec("CREATE TABLE customers (id TEXT PRIMARY KEY, name TEXT NOT NULL)")
}
fn main() {
    for c in db.query[Customer]("SELECT id, name FROM customers") { print(c.name) }
}
"#,
    ),
    entry(
        "J001",
        "the artifact is malformed",
        &[],
        "The file is not an artifact, or it has parts that no compiler writes.",
        "Build the program again from its source.",
    ),
    entry(
        "J002",
        "the artifact was changed after it was built",
        &[345, 354],
        "The contents do not match the seal: the file was edited or damaged.",
        "Do not run it. Get it again from where it was built, or build it again.",
    ),
    entry(
        "J003",
        "nobody you trust signed the artifact",
        &[347],
        "The signature is missing, wrong or made with another key, or the rules about trust cannot be applied.",
        "Sign the build with --sign and a key that the Doomfile or --trust names. Do not remove the rule to make it pass.",
    ),
    entry(
        "J004",
        "the bytecode has an illegal instruction",
        &[],
        "An instruction, a constant or a call is one that the compiler never writes.",
        "Do not run it. Build the program again from its source.",
    ),
    entry(
        "J005",
        "the bytecode would corrupt its stack",
        &[],
        "The instructions take values that are not there, or run past their end.",
        "Do not run it. Build the program again from its source.",
    ),
    entry(
        "J006",
        "the bytecode does more than it declares",
        &[250],
        "It uses a capability that is not in the manifest of its module.",
        "Do not run it. Build the program again from its source.",
    ),
    entry(
        "J007",
        "the artifact is for another version of Doom",
        &[],
        "It needs protections that this version does not have, or it is not an artifact.",
        "Use a newer version of Doom.",
    ),
    entry(
        "J008",
        "the artifact needs more than the policy allows",
        &[250],
        "The --policy file does not grant everything the program declares.",
        "Reduce what the program needs, or ask whoever owns the policy.",
    ),
    entry(
        "J009",
        "the artifact has a known flaw",
        &[798, 78, 250],
        "It holds a key, may start a shell, or may do something that nothing in it uses. This compiler would not have built it.",
        "Build the program with this version of Doom and correct what it reports.",
    ),
    entry(
        "J010",
        "nobody approved the rules in the Doomfile or Deployfile",
        &[284, 269],
        "The rules that decide what may run here were changed after a person signed them, or were never signed by the person who must.",
        "Ask the person who holds the key to look at the rules and run doom approve, or restore the approved file.",
    ),
    entry(
        "J011",
        "this server has not deployed the program as it is",
        &[345, 494],
        "A server runs only programs that it built from their source itself, with the rules that are in its Deployfile now. The rules changed, the program came another way, or it is not what its source gives.",
        "Run doom deploy with the package again. If the package itself is refused, build it with doom pack from the source.",
    ),
    entry(
        "J012",
        "the program does not fit this server",
        &[1188, 552],
        "A secret, a table or a column is missing, a table numbers its records, or the program could read or change what protects the server: its rules, keys, log or database file.",
        "Set the secret, correct the query, or move these files out of the directories that the program may use.",
    ),
    entry(
        "R001",
        "a number became too large",
        &[190],
        "The result does not fit into 64 bits. Doom stops instead of going on with a wrong number.",
        "Check the size of numbers from outside before calculating with them.",
    ),
    entry(
        "R002",
        "there is no such item",
        &[125, 129],
        "The program asked for an item before the start or after the end of a list or string, or for a slice that begins after it ends.",
        "Compare with len(list) first, or visit the items with for.",
    ),
    entry(
        "R003",
        "division by zero",
        &[369],
        "The divisor was 0.",
        "Compare the divisor with 0 first.",
    ),
    entry(
        "R004",
        "a value has the wrong type",
        &[704],
        "A value from outside, such as a cell of a database, does not have the type the program states.",
        "Correct the type in the struct. Use Option for a column that can be NULL.",
    ),
    entry(
        "R005",
        "a variable has no value",
        &[457],
        "The bytecode reads a variable that was never set. The compiler does not write such code.",
        "Build the program again from its source.",
    ),
    entry(
        "R010",
        "the program took too many steps",
        &[400, 835],
        "It used up its budget, so an endless loop or a very large input cannot keep the computer busy.",
        "Look for a loop that does not end. If the work is really that large, raise --fuel or the limit in the Doomfile.",
    ),
    entry(
        "R011",
        "functions call each other too deeply",
        &[674],
        "A function calls itself without an end, or too often.",
        "Check what ends the recursion, or use a loop.",
    ),
    entry(
        "R012",
        "a value is too large",
        &[770, 400],
        "A string, a list or a file is over its limit, or all values together are.",
        "Read or build less at once, for example with LIMIT in a query, or a large file with fs.lines.",
    ),
    entry(
        "R020",
        "the program may not do that",
        &[250, 918],
        "The capability was not granted, or not for this resource. The same code stops a request to a private address, a change during a GET request or by a tool that only reads, and a redirect to another server.",
        "Compare the call with needs and with [grants] in the Doomfile. Do not widen them without asking whoever deploys the program.",
    ),
    entry(
        "R021",
        "the path leads out of its directory",
        &[22, 59],
        "Parts such as .. or a link would lead to a file that was not granted.",
        "Use only a name that you checked, for example with expect(name, \"[a-z0-9-]+\").",
    ),
    entry(
        "R030",
        "a secret would have left the program",
        &[200, 532],
        "A value that contains a secret reached a page, a file, a database, a program or the network.",
        "See B030.",
    ),
    entry(
        "R031",
        "text that is not constant would have run as code",
        &[89, 78, 94],
        "A statement or page was put together while the program ran, or an interpreter got text from outside.",
        "See B020 and B022.",
    ),
    entry(
        "R032",
        "text from outside chose a server, or who gets a mail",
        &[918],
        "The address of a request or of a mail came from outside.",
        "See B031.",
    ),
    entry(
        "R033",
        "an argument from outside looks like an option",
        &[88],
        "Text that begins with - can switch a program to do something else.",
        "Put a fixed text in front, such as \"./{name}\", or give an option and its value as two items: [\"--name\", name].",
    ),
    entry(
        "R034",
        "a value stood where HTML is not safe",
        &[79],
        "The page has a value in a place where it could run as code. Or the page around the form of the log-in does not have it at a place where it stays whole.",
        "See B021.",
    ),
    entry("R035", "the key of hmac was not a secret", &[321], "Anyone could make the same check code.", "See B032."),
    entry("R036", "a password was hashed too fast", &[916], "hash does not protect a password.", "See B034."),
    entry(
        "R037",
        "this could have shown what belongs to somebody else",
        &[639, 22],
        "A query or file name used the request but not who is signed in. Or the name of the file could have led to the folder of somebody else: a person's name with a separator in it, an empty part, a part such as . or .., or other letters than those on the disk. Or the name was joined with something else to a text that somebody else could get too: with \"{user}-{id}\", ann-b with 1 is ann with b-1. Or a mail with data of the person who is signed in went to somebody else.",
        "See B035. Where people have names that cannot be folders, use hash(user) as the name of the folder. In a joined text, use hash(user) or a character that no name has, or compare each value by itself.",
    ),
    entry(
        "R038",
        "a secret was about to decide what the program does",
        &[203, 208, 385],
        "The program asked something about a secret and would have done one thing or another. Whoever watches would learn the answer.",
        "See B036.",
    ),
    entry(
        "R040",
        "a value did not pass its check",
        &[20],
        "Text from outside does not have the form that expect, int or json.parse asks for, text.split or text.replace was to look for an empty text, a new password is too short, a moment is not in the years 1 to 9999, or a file from a visitor is not what its new name says.",
        "This is the protection at work. If good text is refused, correct the pattern or type. Where the program should go on, json.read, text.decimal and time.parse give none instead. Ask upload.kind before upload.save.",
    ),
    entry(
        "R041",
        "the number of a record was used as a reference",
        &[639, 340],
        "A number that a table uses as its key was on its way into a link, a form, a redirect or a JSON answer, or a visitor asked for a record by such a number. The database told the runtime that the column is a key.",
        "See B042.",
    ),
    entry(
        "R042",
        "a function was called in a way that its contract forbids",
        &[573, 628],
        "A condition that the function states with 'requires' did not hold for these arguments. The function did not begin.",
        "Test the values before the call. doom prove lists each 'requires', and says which ones cannot be broken.",
    ),
    entry(
        "R043",
        "a function did not keep its contract",
        &[682],
        "A condition that the program states about itself did not hold: an 'ensures' when a function returned, an 'invariant' or 'decreases' of a loop, a 'check', or what a struct 'keeps', for a value that was just made or came from the database. Nothing after it was executed, and no result of the function reached anybody.",
        "Run doom prove: it lists each condition, and shows values with which one breaks. Correct the code, or the condition if it promises too much.",
    ),
    entry(
        "R044",
        "something about a person would have gone to an AI model",
        &[359, 200],
        "The question held something about somebody who is signed in, and nothing in the program says that it may leave.",
        "See B045.",
    ),
    entry(
        "R046",
        "the migrations do not fit what ran on this database",
        &[],
        "Every migration runs once for a database, and the runtime keeps a record of it. What ran must be the beginning of what the program has, with the same text. The database was not touched.",
        "Never change, remove or reorder a migration that ran somewhere: put it back and write a new one below the last. doom db status --db FILE lists what ran. For a database with nothing but tests in it, delete the file.",
    ),
    entry(
        "R050",
        "something outside the program failed",
        &[],
        "The database refused the statement, a file or program could not be used, a server did not answer, a mail was not taken, or a secret was not set.",
        "Read the message and the line below it. A secret NAME is set as DOOM_SECRET_NAME in the environment. A folder of fs.write has to be there already, because Doom makes none. Where the program should go on without a server, use http.try_get or http.try_post.",
    ),
    entry(
        "R099",
        "Doom itself failed",
        &[],
        "This is an error in Doom, not in the program. It stopped so that nothing unsafe could follow.",
        "Please report it with the smallest program that shows it.",
    ),
];

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    /// Every code in the sources of the workspace, and in the tables of SPEC.md.
    fn codes(text: &str, before: &str, after: &str) -> BTreeSet<String> {
        let is =
            |c: &str| c.len() == 4 && "BJR".contains(&c[..1]) && c[1..].bytes().all(|b| b.is_ascii_digit());
        let pieces = text.split(before).skip(1).filter_map(|rest| rest.split_once(after));
        pieces.map(|(code, _)| code).filter(|code| is(code)).map(String::from).collect()
    }

    #[test]
    fn every_code_is_explained_once() {
        let known: Vec<&str> = ENTRIES.iter().map(|e| e.code).collect();
        let once: BTreeSet<String> = known.iter().map(|c| c.to_string()).collect();
        assert_eq!(known.len(), once.len());
        assert!(known.windows(2).all(|w| (w[0].starts_with(&w[1][..1])) <= (w[0] < w[1])), "in order");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let spec = std::fs::read_to_string(root.join("SPEC.md")).unwrap();
        assert_eq!(codes(&spec, "\n| ", " |"), once, "the tables of SPEC.md");
        let mut used = BTreeSet::new();
        let crates = ["doom-syntax", "doom-check", "doom-code", "doom-judge", "doom-vm", "doom-cli"];
        let mut folders = crates.map(|krate| root.join("crates").join(krate).join("src")).to_vec();
        while let Some(folder) = folders.pop() {
            for file in std::fs::read_dir(folder).unwrap() {
                let path = file.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    used.extend(codes(&std::fs::read_to_string(path).unwrap(), "\"", "\""));
                }
            }
        }
        assert_eq!(used.difference(&once).collect::<Vec<_>>(), Vec::<&String>::new());
    }

    #[test]
    fn every_build_error_has_an_example_that_does_what_it_says() {
        for e in ENTRIES {
            assert!(!e.title.ends_with('.') && e.why.ends_with('.') && e.fix.ends_with('.'), "{}", e.code);
            let Some((wrong, right)) = e.example else {
                // An approval is not something that a source file can show.
                assert!(
                    !e.code.starts_with('B') || ["B014", "B015"].contains(&e.code),
                    "{} needs an example",
                    e.code
                );
                continue;
            };
            let found = |src: &str| match doom_syntax::parse(src) {
                Err(_) => vec!["B001".to_string()],
                Ok(module) => match doom_check::check(&[module]) {
                    Err(found) => found.iter().map(|f| f.code.to_string()).collect(),
                    Ok(c) => {
                        let tables = &c.package.migrations;
                        let looked = crate::tables::look(&c.statements, tables, None, crate::tables::BUDGET);
                        looked.unwrap().wrong.iter().map(|_| "B046".to_string()).collect()
                    }
                },
            };
            let codes = found(wrong);
            assert!(!codes.is_empty() && codes.iter().all(|c| c == e.code), "{}: {codes:?}", e.code);
            assert_eq!(found(right), Vec::<String>::new(), "{}", e.code);
        }
        assert!(find("b042").is_some() && find("B999").is_none());
    }
}
