//! What an editor shows about the names that the language itself has.

/// A name, how it is written, and what it does.
pub(crate) struct Name {
    pub name: &'static str,
    pub form: &'static str,
    pub what: &'static str,
}

const fn n(name: &'static str, form: &'static str, what: &'static str) -> Name {
    Name { name, form, what }
}

pub(crate) const BUILTINS: &[Name] = &[
    n("input", "input(name: Str) -> Str", "What the user or caller gave under this name. It is untrusted, and also secret if the name sounds like a password or token."),
    n("secret", "secret(\"NAME\") -> Str", "The environment variable DOOM_SECRET_NAME. Needs secrets(\"NAME\"). It is never shown and decides nothing."),
    n("print", "print(x)", "Writes one line for the person who runs the program. Secrets become [REDACTED]."),
    n("respond", "respond(x)", "Writes to the visitor. Html goes out as it is, and anything else is escaped. A secret does not compile."),
    n("html", "html(\"<p>{name}</p>\") -> Html", "A piece of a page. Every value is escaped for the place where it stands."),
    n("expect", "expect(text: Str, \"[a-z]+\") -> Str", "Stops the program unless the whole text has this form. The pattern has to say which characters it allows."),
    n("hash", "hash(x) -> Str", "SHA-256 as hex. For passwords use password.hash."),
    n("len", "len(x) -> Int", "The number of characters of a text, or of items of a list or map."),
    n("str", "str(x) -> Str", "The text form of a value."),
    n("int", "int(x: Str) -> Int", "Reads a whole number. Stops the program if the text is none."),
    n("push", "push(list: List[T], item: T) -> List[T]", "A new list with one more item."),
    n("map", "map() -> Map[T]", "An empty map with texts as keys."),
    n("put", "put(map: Map[T], key: Str, value: T) -> Map[T]", "A new map in which the key has this value."),
    n("keys", "keys(map: Map[T]) -> List[Str]", "The keys of a map, in order."),
    n("db.query", "db.query[Row](\"SELECT ... WHERE name = {name}\") -> List[Row]", "Reads from the database. Every value is bound and never becomes part of the statement. Needs db."),
    n("db.exec", "db.exec(\"INSERT INTO t VALUES ({x})\") -> Int", "Changes the database and says how many rows changed. Every value is bound. Needs db."),
    n("fs.read", "fs.read(path: Str) -> Str", "The text of a file below a folder of fs.read(\"...\")."),
    n("fs.write", "fs.write(path: Str, x)", "Writes a file below a folder of fs.write(\"...\")."),
    n("exec", "exec(\"program\", args: List[Str]) -> Str", "Starts a program without a shell and gives its output. Needs exec(\"program\")."),
    n("net.send", "net.send(\"host\", x) -> Str", "A simulated message to a server. Use http.post for real requests."),
    n("http.get", "http.get(\"https://host/{x}\") -> Response", "Asks a server that is named in needs net(\"https://host\"). Each value becomes one piece of the address."),
    n("http.post", "http.post(\"https://host/\", body) -> Response", "Sends a Str, Json or a form as Map[Str] to a server that is named in needs net(...)."),
    n("http.try_get", "http.try_get(\"https://host/{x}\") -> Option[Response]", "Like http.get, with none where the server cannot be reached or does not answer properly."),
    n("http.try_post", "http.try_post(\"https://host/\", body) -> Option[Response]", "Like http.post, with none where the server cannot be reached or does not answer properly. It may still have done what it was asked."),
    n("json", "json(x) -> Json", "The value as JSON. A secret does not compile."),
    n("json.parse", "json.parse[T](text: Str) -> T", "Reads JSON of exactly this type. Anything else stops the program."),
    n("json.read", "json.read[T](text: Str) -> Option[T]", "Reads JSON that others write. Fields that T does not have are ignored, and none stands for what does not fit. A number for a Str gives its text."),
    n("json.schema", "json.schema[T]() -> Json", "The JSON Schema of a struct, with what /// says about it, for a model that shall answer in this form."),
    n("json.answer", "json.answer(status, x) -> Answer", "JSON as the answer of a handler, with a status such as 201, 400, 403, 404, 409 or 422."),
    n("personal.share", "personal.share(text: Str) -> Str", "Your word that a text about somebody who is signed in may go to somebody else in a mail, or to an AI model. doom review shows every place."),
    n("personal.refuse", "personal.refuse(text: Str) -> Str", "The text itself. It does not compile if the text is about somebody who is signed in and nobody shared it. Modules that ask a model use it."),
    n("hmac", "hmac(secret(\"KEY\"), x) -> Str", "A signature of x with a secret key, as hex."),
    n("random.bytes", "random.bytes(n: Int) -> Str", "n random bytes as hex, 1 to 1024."),
    n("id.new", "id.new() -> Id", "A new random reference to a record."),
    n("id.parse", "id.parse(text: Str) -> Option[Id]", "Reads a reference, or gives none."),
    n("password.hash", "password.hash(password: Str) -> Str", "Argon2id, for storing. A password has at least 15 characters."),
    n("password.verify", "password.verify(password: Str, stored: Option[Str]) -> Bool", "Whether the password belongs to the stored hash. With none it does the same work and answers false."),
    n("secret.equals", "secret.equals(a: Str, b: Str) -> Bool", "Whether two texts are the same, for tokens. The only question about a secret that a program may act on."),
    n("time.now", "time.now() -> Int", "Milliseconds since 1970."),
    n("time.monotonic", "time.monotonic() -> Int", "Milliseconds since the program began."),
    n("log", "log(x)", "One line for the operator, whatever x contains. Needs log."),
    n("redirect", "redirect(\"/notes/{id}\") -> Answer", "Sends the visitor to another page of this server."),
    n("not_found", "not_found(page: Html) -> Answer", "An answer with status 404."),
    n("page", "page(page: Html) -> Answer", "An ordinary answer, for handlers that sometimes give another one."),
    n("file", "file(path: Str) -> Answer", "A picture or another file below a folder of fs.read(\"...\"), or status 404 if there is none."),
    n("text.split", "text.split(s: Str, by: Str) -> List[Str]", "The parts between each `by`."),
    n("text.join", "text.join(parts: List[Str], between: Str) -> Str", "The parts as one text."),
    n("text.url", "text.url(\"/orders/{id}\") -> Str", "The address of a page of this server as a text, for a link that another function makes. Each value stays one piece of it."),
    n("text.trim", "text.trim(s: Str) -> Str", "Without blanks and line ends at both ends."),
    n("text.lower", "text.lower(s: Str) -> Str", "With small letters, for A to Z."),
    n("text.upper", "text.upper(s: Str) -> Str", "With capital letters, for a to z."),
    n("text.contains", "text.contains(s: Str, part: Str) -> Bool", "Whether the part is in the text."),
    n("text.starts_with", "text.starts_with(s: Str, part: Str) -> Bool", "Whether the text begins with the part."),
    n("text.ends_with", "text.ends_with(s: Str, part: Str) -> Bool", "Whether the text ends with the part."),
    n("text.replace", "text.replace(s: Str, old: Str, new: Str) -> Str", "With every `old` replaced."),
    n("text.slice", "text.slice(s: Str, from: Int, to: Int) -> Str", "The characters from `from` up to but without `to`."),
    n("text.find", "text.find(s: Str, part: Str) -> Option[Int]", "Where the part first stands."),
    n("text.decimal", "text.decimal(s: Str, places: Int) -> Option[Int]", "A decimal number in its smallest units: \"12.5\" with 2 places is 1250. Rounds half away from zero, and gives none for other texts."),
    n("list.slice", "list.slice(l: List[T], from: Int, to: Int) -> List[T]", "The items from `from` up to but without `to`."),
    n("list.reverse", "list.reverse(l: List[T]) -> List[T]", "The items in the opposite order."),
    n("list.sort", "list.sort(l: List[T]) -> List[T]", "The items in order, for Int and Str."),
    n("list.contains", "list.contains(l: List[T], item: T) -> Bool", "Whether the item is in the list."),
    n("list.range", "list.range(from: Int, to: Int) -> List[Int]", "The numbers from `from` up to but without `to`."),
    n("text.repeat", "text.repeat(s: Str, n: Int) -> Str", "The text n times."),
    n("text.pad", "text.pad(s: Str, width: Int, with: Str) -> Str", "The text with this one character on its left until it is so wide. \"7\" with 2 and \"0\" is \"07\"."),
    n("text.pad_end", "text.pad_end(s: Str, width: Int, with: Str) -> Str", "The text with this one character on its right until it is so wide, for columns."),
    n("text.count", "text.count(s: Str, part: Str) -> Int", "How often the part is in the text, without overlaps."),
    n("text.line", "text.line(s: Str) -> Str", "The text on one line: a line break in it is written as \\n. For a line of a file with something from outside in it."),
    n("text.lines", "text.lines(s: Str) -> List[Str]", "The lines of a text, with either kind of line end."),
    n("list.sum", "list.sum(l: List[Int]) -> Int", "All numbers together, and 0 for none."),
    n("list.min", "list.min(l: List[Int]) -> Option[Int]", "The smallest number."),
    n("list.max", "list.max(l: List[Int]) -> Option[Int]", "The largest number."),
    n("list.unique", "list.unique(l: List[T]) -> List[T]", "Each item once, where it first stands."),
    n("list.join", "list.join(l: List[T], more: List[T]) -> List[T]", "The items of both lists, one after the other."),
    n("list.index", "list.index(l: List[T], item: T) -> Option[Int]", "Where the item first stands."),
    n("time.text", "time.text(ms: Int) -> Str", "A moment such as 2026-12-30T14:05:09Z, in UTC."),
    n("time.day", "time.day(ms: Int) -> Str", "The day of a moment, such as 2026-12-30, in UTC."),
    n("time.parse", "time.parse(s: Str) -> Option[Int]", "The moment that 2026-12-30, 2026-12-30T14:05Z or 2026-12-30T14:05:09+01:00 stands for."),
    n("time.parts", "time.parts(ms: Int) -> Time", "The year, month, day, hour, minute, second and weekday of a moment, in UTC."),
    n("time.of", "time.of(year: Int, month: Int, day: Int) -> Option[Int]", "The beginning of a day, or none if there is no such day."),
    n("time.format", "time.format(ms: Int, \"DD.MM.YYYY hh:mm\") -> Str", "A moment in a form of YYYY, MM, M, MMM, DD, d, ddd, hh, mm, ss and punctuation, in UTC."),
    n("time.add_months", "time.add_months(ms: Int, n: Int) -> Int", "The same day n months later, or the last day of that month."),
    n("fs.exists", "fs.exists(path: Str) -> Bool", "Whether there is a file below a folder of fs.read(\"...\")."),
    n("fs.list", "fs.list(folder: Str) -> List[Str]", "The names of the files in a folder of fs.read(\"...\"), sorted."),
    n("fs.lines", "fs.lines(path: Str, from: Int) -> List[Str]", "At most 10,000 lines of a file, beginning with line `from`. The first is 0, and an empty list is the end."),
    n("fs.append", "fs.append(path: Str, x)", "Adds to the end of a file below a folder of fs.write(\"...\")."),
    n("upload.name", "upload.name(file: Upload) -> Str", "What the visitor calls the file. It can be anything."),
    n("upload.size", "upload.size(file: Upload) -> Int", "The number of bytes."),
    n("upload.kind", "upload.kind(file: Upload) -> Str", "What the file is by its first bytes: an ending such as \"png\", or \"\" if it is not known."),
    n("upload.text", "upload.text(file: Upload) -> Option[Str]", "What is in a text file, or none if it is no text."),
    n("upload.save", "upload.save(file: Upload, path: Str) -> Bool", "Stores the file below a folder of fs.write(\"...\"), if the ending fits. Answers false if there is a file of this name."),
    n("mail.send", "mail.send(to: Str, subject: Str, body) -> Bool", "Sends a mail, to the person who is signed in or to an address in the source. The body is text, or a page of html(...). Answers false if there were too many."),
    n("account.create", "account.create(name: Str, password: Str) -> Option[Str]", "Makes an account that Doom keeps, and gives the name as it is kept, or none if it is taken or cannot be a name."),
    n("account.invite", "account.invite(address: Str) -> Bool", "Sends a link by which somebody chooses a password and gets an account. False if there were too many."),
    n("account.remove", "account.remove(name: Str)", "Ends an account and all of its sessions."),
    n("upload.sample", "upload.sample(name: Str, hex: Str) -> Upload", "A file for a test, with its bytes in hex."),
];

pub(crate) const CAPABILITIES: &[Name] = &[
    n("db", "needs db", "One SQLite database."),
    n("fs.read", "needs fs.read(\"data/\")", "Reading files below these folders."),
    n("fs.write", "needs fs.write(\"out/\")", "Writing files below these folders."),
    n("exec", "needs exec(\"program\")", "Starting these programs, without a shell."),
    n("net", "needs net(\"https://api.example.com\")", "Requests to these servers."),
    n(
        "net.header",
        "needs net.header(\"https://api.example.com Api-Version: 2\")",
        "A header with a fixed value that is added to every request to this server.",
    ),
    n(
        "net.key",
        "needs net.key(\"https://api.example.com Authorization: Bearer <API_KEY>\")",
        "A key that is added to every request to this server and that the program never sees.",
    ),
    n("secrets", "needs secrets(\"API_KEY\")", "Reading the environment variable DOOM_SECRET_API_KEY."),
    n("mail", "needs mail(\"smtp.example.com\")", "Handing mail to this server, with the secrets MAIL_USER and MAIL_PASSWORD, which the program never sees."),
    n("log", "needs log", "Records for the operator."),
    n("http.serve", "needs http.serve(\"8080\")", "A web server on this port."),
];

pub(crate) const KEYWORDS: &[Name] = &[
    n("module", "module name", "The first line of a file. Other files import it under this name."),
    n(
        "import",
        "import name",
        "Uses the module name.doom beside the entry, or a dependency of the Doomfile. After pub import, whoever imports this module can use the public names of that one as if they stood here.",
    ),
    n("needs", "needs db, fs.read(\"data/\")", "All that this module may do outside of itself."),
    n("fn", "fn name(x: Int) -> Int { ... }", "A function."),
    n("pub", "pub fn, pub struct, pub import", "Lets other modules use it."),
    n("struct", "struct Name { field: Type }", "A type with named fields."),
    n(
        "enum",
        "enum State { Open, Paid(Int) }",
        "A type with one of several kinds of values. State.Paid(5) makes one, and match takes it apart. If no variant holds a value, State.name(s) and State.parse(text) turn it into text and back, and State.all() is the list of all.",
    ),
    n("const", "const LIMIT = 100", "A name for a number, true, false or a text, for all of the module."),
    n("let", "let name = value", "A new variable. Also: let name = option else { return }"),
    n("if", "if condition { ... } else { ... }", "Also a value: let x = if condition { 1 } else { 2 }"),
    n("else", "if condition { ... } else { ... }", "Also: let name = option else { return }"),
    n("while", "while condition { ... }", ""),
    n(
        "for",
        "for item in list { ... }",
        "Also: for key, value in map { ... }, and a new list: [value for item in list if condition]",
    ),
    n("in", "for item in list { ... }", ""),
    n("break", "break", "Leaves the loop."),
    n("continue", "continue", "Goes on with the next round of the loop."),
    n(
        "match",
        "match option { some(x) => ..., none => ... }",
        "Opens an Option, or an enum with an arm for each variant. For an Option often shorter: option ?? value",
    ),
    n("return", "return value", ""),
    n("true", "true", ""),
    n("false", "false", ""),
    n("some", "some(value)", "An Option that holds a value."),
    n("none", "none", "An Option that holds nothing."),
    n(
        "route",
        "route GET \"/path/{id}\" login => handler",
        "Which function answers a request, and who may ask: public, login or guard(f).",
    ),
    n(
        "login",
        "login \"/login\" => account, page",
        "The log-in of the server, or a route for people who are signed in. With 'accounts' Doom keeps them: login \"/login\" accounts => page",
    ),
    n(
        "accounts",
        "login \"/login\" accounts second_factor mail \"https://notes.example.com\" open => page",
        "Doom keeps the accounts, with new passwords, a list of the sessions and more. The page is fn(title: Str, form: Html) -> Html.",
    ),
    n(
        "second_factor",
        "login \"/login\" accounts second_factor => page",
        "People can add codes from an app to their password. With 'required' after it they have to.",
    ),
    n(
        "fresh",
        "route POST \"/delete\" login fresh \"5m\" => handler",
        "Asks for the password again if it was given longer ago than this.",
    ),
    n(
        "migrate",
        "migrate \"001 name\" { db.exec(\"...\") }",
        "Changes the tables once for each database, before main. One that ran is never changed: write a new one below it.",
    ),
    n("public", "route GET \"/\" public => handler", "Everybody may use this route."),
    n(
        "guard",
        "route GET \"/\" guard(who) => handler",
        "Whoever gets a name from this function may use the route.",
    ),
    n(
        "shared",
        "route GET \"/\" login shared => handler",
        "Everybody who is signed in may see and change the same data.",
    ),
    n(
        "upload",
        "route POST \"/\" login upload => handler",
        "This route takes a form with files. Its handler has files: Map[Upload] as its last parameter.",
    ),
    n(
        "live",
        "route GET \"/\" login live => handler",
        "This page changes without a reload, with the script of Doom. With a time, live \"10s\", it also asks for itself. The POST routes of its forms say live too.",
    ),
    n(
        "every",
        "every \"10m\" => handler",
        "A function that the server runs again and again, after so many seconds (s), minutes (m), hours (h) or days (d).",
    ),
    n("daily", "daily \"03:00\" => handler", "A function that the server runs once a day, at this time in UTC."),
    n(
        "json",
        "route POST \"/api\" public json => handler",
        "This route takes JSON of the type that the last parameter of its handler has. Anything else is answered with 400.",
    ),
    n(
        "tools",
        "tools \"/mcp\"",
        "The path at which AI agents find the tools of this program, over the Model Context Protocol.",
    ),
    n(
        "tool",
        "tool name guard(who) reads => function",
        "A function that AI agents may call. The /// above it tells them what it does, and its parameters are the arguments.",
    ),
    n(
        "aside",
        "route POST \"/ask\" login aside => handler",
        "This route or tool may ask other servers and changes nothing here, so nobody waits while it takes long. Another request stores the answer.",
    ),
    n(
        "reads",
        "tool name guard(who) reads => function",
        "This tool changes nothing, so an agent may call it without asking anybody.",
    ),
];

/// Words that mean something only in or beside a contract.
pub(crate) const CONTRACTS: &[Name] = &[
    n(
        "requires",
        "requires amount > 0",
        "What has to hold when the function is called. The machine checks it for every call, and stops the program with R042.",
    ),
    n(
        "ensures",
        "ensures result >= 0",
        "What holds when the function returns. The machine checks it for every call, and stops the program with R043.",
    ),
    n(
        "invariant",
        "invariant total >= 0",
        "Below the head of a loop: what holds before the first round and after each one. The machine checks it, and stops the program with R043.",
    ),
    n(
        "decreases",
        "decreases len(list) - i",
        "Below the head of a `while`: a number that is never below 0 and gets smaller with each round, so that the loop ends. The machine checks it, and stops the program with R043.",
    ),
    n(
        "keeps",
        "keeps from <= to",
        "Below a struct: what holds for every value of it. The machine checks it wherever a value is made, also from JSON and the database, and stops the program with R043.",
    ),
    n(
        "check",
        "check total >= 0",
        "A statement: what holds at this place. The machine checks it, and stops the program with R043.",
    ),
    n("all", "all x in list: x > 0", "Whether the condition holds for every item. It is true for an empty list."),
    n("any", "any x in list: x > 0", "Whether the condition holds for one item at least. It is false for an empty list."),
    n("result", "result", "What the function gives back, in an `ensures`."),
    n("done", "done", "How many rounds are over, in an `invariant` of a `for`."),
];

/// The words that begin a line with a contract.
pub(crate) const HEADS: [&str; 6] = ["requires", "ensures", "invariant", "decreases", "keeps", "check"];

pub(crate) const TYPES: &[Name] = &[
    n("Int", "Int", "A whole number of 64 bits. It never wraps around."),
    n("Bool", "Bool", "true or false."),
    n("Str", "Str", "Text."),
    n("Id", "Id", "A random reference to a record."),
    n("Html", "Html", "A piece of a page, made only by html(...)."),
    n("Json", "Json", "Data for programs, made only by json(...)."),
    n("Upload", "Upload", "A file that a visitor sent, in a route that says upload."),
    n(
        "Time",
        "Time { year, month, day, hour, minute, second, weekday }",
        "The parts of a moment. Weekday 1 is Monday.",
    ),
    n(
        "account.Page",
        "enum account.Page { SignIn, Again, Account, Password, Factor, Mail, New }",
        "Which page of the accounts a form of Doom is for.",
    ),
    n("Answer", "Answer", "What redirect, not_found, page, file and json.answer make."),
    n("List", "List[T]", "Items of one type, in order."),
    n("Map", "Map[T]", "Values by text."),
    n("Option", "Option[T]", "some(value) or none."),
    n("Request", "Request { method, path, query, form, headers, body }", "What a visitor sent."),
    n("Response", "Response { status: Int, body: Str }", "What another server answered."),
];

/// Everything that is called `name`.
pub(crate) fn find(name: &str) -> impl Iterator<Item = &'static Name> + '_ {
    [BUILTINS, CAPABILITIES, KEYWORDS, TYPES].into_iter().flatten().filter(move |n| n.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use doom_code::{Builtin, Cap};
    use std::collections::BTreeSet;

    #[test]
    fn nothing_that_the_language_has_is_left_out() {
        let shown: BTreeSet<&str> = BUILTINS.iter().map(|n| n.name).collect();
        assert_eq!(shown.len(), BUILTINS.len());
        // The names that only the compiler writes are not for authors.
        let all = Builtin::ALL.iter().map(|b| b.name());
        let known: BTreeSet<&str> =
            all.filter(|n| Builtin::from_source(n).is_some()).chain(["json"]).collect();
        assert_eq!(shown, known);
        let shown: BTreeSet<&str> = CAPABILITIES.iter().map(|n| n.name).collect();
        assert_eq!(shown, Cap::ALL.iter().map(|c| c.name()).collect());
    }

    #[test]
    fn a_signature_begins_with_its_name() {
        for n in BUILTINS {
            assert!(n.form.starts_with(n.name) && !n.what.is_empty(), "{}", n.name);
        }
    }
}
