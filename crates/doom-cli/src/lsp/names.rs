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
];

pub(crate) const CAPABILITIES: &[Name] = &[
    n("db", "needs db", "One SQLite database."),
    n("fs.read", "needs fs.read(\"data/\")", "Reading files below these folders."),
    n("fs.write", "needs fs.write(\"out/\")", "Writing files below these folders."),
    n("exec", "needs exec(\"program\")", "Starting these programs, without a shell."),
    n("net", "needs net(\"https://api.example.com\")", "Requests to these servers."),
    n(
        "net.key",
        "needs net.key(\"https://api.example.com Authorization: Bearer <API_KEY>\")",
        "A key that is added to every request to this server and that the program never sees.",
    ),
    n("secrets", "needs secrets(\"API_KEY\")", "Reading the environment variable DOOM_SECRET_API_KEY."),
    n("log", "needs log", "Records for the operator."),
    n("http.serve", "needs http.serve(\"8080\")", "A web server on this port."),
];

pub(crate) const KEYWORDS: &[Name] = &[
    n("module", "module name", "The first line of a file. Other files import it under this name."),
    n(
        "import",
        "import name",
        "Uses the module name.doom beside the entry, or a dependency of the Doomfile.",
    ),
    n("needs", "needs db, fs.read(\"data/\")", "All that this module may do outside of itself."),
    n("fn", "fn name(x: Int) -> Int { ... }", "A function."),
    n("pub", "pub fn, pub struct", "Lets other modules use it."),
    n("struct", "struct Name { field: Type }", "A type with named fields."),
    n("let", "let name = value", "A new variable."),
    n("if", "if condition { ... } else { ... }", ""),
    n("else", "if condition { ... } else { ... }", ""),
    n("while", "while condition { ... }", ""),
    n("for", "for item in list { ... }", "Also: for key, value in map { ... }"),
    n("in", "for item in list { ... }", ""),
    n("match", "match option { some(x) => ..., none => ... }", "Opens an Option."),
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
        "The log-in of the server, or a route for people who are signed in.",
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
];

/// Words that mean something only between the head of a function and its body.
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
    n("result", "result", "What the function gives back, in an `ensures`."),
];

pub(crate) const TYPES: &[Name] = &[
    n("Int", "Int", "A whole number of 64 bits. It never wraps around."),
    n("Bool", "Bool", "true or false."),
    n("Str", "Str", "Text."),
    n("Id", "Id", "A random reference to a record."),
    n("Html", "Html", "A piece of a page, made only by html(...)."),
    n("Json", "Json", "Data for programs, made only by json(...)."),
    n("Answer", "Answer", "What redirect, not_found, page and file make."),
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
