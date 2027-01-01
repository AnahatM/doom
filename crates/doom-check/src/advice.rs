//! What to write instead of a name from another language, or of one that is misspelt. A message that leads to
//! the right program in one step saves a person, or a model, the wrong ones between.

use doom_code::Builtin;
use std::cell::RefCell;
use std::collections::HashMap;

/// Names that other languages have, and what Doom has for them.
type Table = &'static [(&'static [&'static str], &'static str)];

const TYPES: Table = &[
    (&["String", "string", "str", "char", "Char", "Text"], "write Str"),
    (
        &[
            "int", "Integer", "integer", "long", "i64", "i32", "i16", "i8", "u64", "u32", "u16", "u8",
            "usize", "isize", "BigInt",
        ],
        "write Int",
    ),
    (&["bool", "Boolean", "boolean"], "write Bool"),
    (
        &["Float", "float", "f64", "f32", "double", "Double", "Decimal", "number", "Number"],
        "there are no fractions: count the smallest unit, such as cents, in an Int, and read \"12.50\" with \
         text.decimal(text, 2)",
    ),
    (&["Vec", "Array", "list", "Set", "HashSet", "Slice"], "write List[...] with the type of its items"),
    (
        &["HashMap", "BTreeMap", "Dict", "dict", "Record", "Object", "object"],
        "write Map[...] with the type of its values; the keys are always Str",
    ),
    (&["Result", "Optional", "Maybe"], "write Option[...], which is some(x) or none; there is no Result"),
    (&["Uuid", "UUID", "uuid"], "write Id"),
    (
        &["Date", "DateTime", "Instant", "Time", "datetime"],
        "write Int, the milliseconds since 1970 that time.now() gives",
    ),
    (&["void", "Void", "None"], "leave out '->' if a function gives nothing"),
    (&["any", "Any", "unknown", "Value"], "declare a struct with the fields that you need"),
    (&["HttpRequest"], "write Request"),
    (&["HttpResponse"], "write Html, Json or Answer"),
];

const FUNCTIONS: Table = &[
    (&["println", "printf", "echo", "puts", "console.log", "fmt.Println"], "write print(x)"),
    (&["to_string", "toString", "String", "string", "repr"], "write str(x)"),
    (
        &["parse_int", "parseInt", "Number", "atoi", "to_int", "toInt"],
        "write text.decimal(text, 0), which gives an Option, or int(text), which stops if it is no number",
    ),
    (&["parseFloat", "parse_float", "float"], "write text.decimal(text, 2), which gives an Option of cents"),
    (
        &["env", "getenv", "env.get", "os.getenv", "os.environ.get"],
        "write secret(\"NAME\") with needs secrets(\"NAME\"), or input(\"name\") for what is no secret",
    ),
    (
        &[
            "open",
            "read_file",
            "readFile",
            "fs.readFile",
            "fs.readFileSync",
            "fs.read_file",
            "fs.read_to_string",
        ],
        "write fs.read(\"folder/name\") with needs fs.read(\"folder/\")",
    ),
    (
        &["write_file", "writeFile", "fs.writeFile", "fs.writeFileSync", "fs.write_file"],
        "write fs.write(\"folder/name\", text) with needs fs.write(\"folder/\")",
    ),
    (
        &["fetch", "requests.get", "axios.get", "http.request", "http.fetch"],
        "write http.get(\"https://host/...\") with needs net(\"https://host\")",
    ),
    (
        &["requests.post", "axios.post"],
        "write http.post(\"https://host/...\", body) with needs net(\"https://host\")",
    ),
    (
        &["now", "time", "clock", "time.time", "datetime.now", "Date.now"],
        "write time.now(), milliseconds since 1970",
    ),
    (&["range", "iter", "enumerate"], "write for i in list.range(0, len(xs)) { }"),
    (
        &["format", "sprintf", "fmt.Sprintf"],
        "write \"{name}\" or \"{user.name}\": a hole holds a variable or a field",
    ),
    (&["uuid", "uuid4", "uuid.uuid4", "uuid.v4", "crypto.randomUUID", "id.random"], "write id.new()"),
    (&["sha256", "md5", "hashlib.sha256"], "write hash(x), or password.hash(x) for a password"),
    (
        &["escape", "html.escape", "htmlspecialchars", "escape_html"],
        "a hole in html(\"...\") is escaped already",
    ),
    (
        &["encodeURIComponent", "encodeURI", "urlencode", "url_encode", "url.quote", "quote", "text.link"],
        "write text.url(\"/orders/{x}\"), or the address in html(\"<a href=...>\"): each value is encoded there",
    ),
    (
        &["json.dumps", "json.stringify", "JSON.stringify", "json.encode", "to_json", "json.build"],
        "write json(x)",
    ),
    (
        &["json.loads", "JSON.parse", "json.decode"],
        "write json.read[Name](text), where Name is a struct with the fields that you need",
    ),
    (&["sorted", "sort"], "write list.sort(xs)"),
    (&["reversed", "reverse"], "write list.reverse(xs)"),
    (&["dict", "Map", "Map.new", "HashMap.new"], "write map() and put(m, \"key\", value)"),
    (&["list", "List", "Vec.new"], "write []"),
    (&["Some"], "write some(x)"),
    (
        &["panic", "exit", "throw", "raise", "assert", "Err"],
        "there are no exceptions: give an Option, or say what must hold with 'requires' and 'ensures'",
    ),
    (
        &["random", "rand", "random.randint", "Math.random"],
        "write random.bytes(32) for a token, or id.new() for a record",
    ),
    (
        &["system", "os.system", "subprocess.run", "exec.run"],
        "write exec(\"program\", [\"argument\"]) with needs exec(\"program\")",
    ),
    (&["execute", "db.execute", "db.run"], "write db.exec(\"...\")"),
    (
        &["query", "db.fetch", "db.fetchall", "db.select", "db.get"],
        "write db.query[Row](\"SELECT ...\"), where Row is a struct with a field for each column",
    ),
    (&["length", "size", "count", "text.len", "text.length", "list.len", "list.length"], "write len(x)"),
    (&["append", "list.push", "list.append"], "write xs = push(xs, x)"),
];

/// What a method does elsewhere. `X` is the value before the dot.
const METHODS: Table = &[
    (&["len", "length", "size", "count"], "write len(X)"),
    (&["is_empty", "isEmpty"], "write len(X) == 0"),
    (&["push", "append", "add"], "write X = push(X, value)"),
    (&["insert", "set", "put"], "write X = put(X, \"key\", value)"),
    (&["get"], "write X[\"key\"] for a map, which gives an Option, or X[0] for a list"),
    (&["keys"], "write keys(X)"),
    (&["items", "entries", "iter"], "write for key, value in X { }"),
    (&["map", "filter"], "write [x.name for x in X if x.open], with any value in front and any condition"),
    (&["forEach", "for_each"], "write for x in X { }"),
    (&["trim", "strip"], "write text.trim(X)"),
    (&["split"], "write text.split(X, \",\")"),
    (&["join"], "write text.join(X, \",\") with the list first"),
    (&["lower", "to_lowercase", "toLowerCase"], "write text.lower(X)"),
    (&["upper", "to_uppercase", "toUpperCase"], "write text.upper(X)"),
    (&["replace", "replaceAll"], "write text.replace(X, \"old\", \"new\")"),
    (&["contains", "includes"], "write text.contains(X, part) or list.contains(X, item)"),
    (&["starts_with", "startsWith", "startswith"], "write text.starts_with(X, part)"),
    (&["ends_with", "endsWith", "endswith"], "write text.ends_with(X, part)"),
    (&["find", "indexOf", "index_of"], "write text.find(X, part), which gives an Option"),
    (&["slice", "substring", "substr"], "write text.slice(X, from, to) or list.slice(X, from, to)"),
    (&["sort", "sorted"], "write list.sort(X)"),
    (&["reverse", "reversed"], "write list.reverse(X)"),
    (&["to_string", "toString"], "write str(X)"),
    (&["parse"], "write text.decimal(X, 0), or int(X), which stops if it is no number"),
    (&["json"], "write json.read[Name](X.body), where Name is a struct with the fields that you need"),
    (&["clone", "copy", "to_owned", "as_str", "as_ref"], "write X, because values never change"),
    (
        &["unwrap", "expect", "unwrap_or", "unwrap_or_default"],
        "write X ?? value, or let y = X else { return }",
    ),
    (&["is_some", "is_none"], "write match X { some(x) => true, none => false }"),
];

const VALUES: Table = &[
    (
        &["null", "nil", "None", "undefined", "NULL"],
        "write none, and open an Option with x ?? value or let y = x else { return }",
    ),
    (&["True"], "write true"),
    (&["False"], "write false"),
    (&["self", "this"], "there are no methods; give the value to a function as a parameter"),
];

/// Advice that was given already. A name is looked at once, because all other names have to be compared with it,
/// and a program can have very many that are wrong.
#[derive(Default)]
pub(crate) struct Advice(RefCell<HashMap<String, String>>);

/// How many names get advice. Whoever has more to correct than this begins with the first ones.
const MOST: usize = 100;

impl Advice {
    pub fn of(&self, name: &str, find: impl FnOnce() -> String) -> String {
        let mut given = self.0.borrow_mut();
        if let Some(advice) = given.get(name) {
            return advice.clone();
        }
        if given.len() >= MOST {
            return String::new();
        }
        given.entry(name.into()).or_insert_with(find).clone()
    }
}

fn known(table: Table, name: &str) -> Option<&'static str> {
    table.iter().find(|(names, _)| names.contains(&name)).map(|(_, advice)| *advice)
}

/// The end of a message, or nothing.
fn end(advice: Option<String>) -> String {
    advice.map(|a| format!("; {a}")).unwrap_or_default()
}

/// The name that is only a slip away.
fn near<'n>(name: &str, all: impl Iterator<Item = &'n str>) -> Option<String> {
    nearest(name, all).map(|other| format!("did you mean {other}?"))
}

/// The name among `all` that somebody meant who wrote `name`.
pub fn nearest<'n>(name: &str, all: impl Iterator<Item = &'n str>) -> Option<&'n str> {
    // Two slips in a short word make any other one.
    let most = if name.len() < 6 { 1 } else { 2 };
    // Names in a package are short, and a hostile one should cost nothing.
    let all = all.filter(|other| name.len() <= 64 && name.len().abs_diff(other.len()) <= most);
    let found = all.map(|other| (distance(name, other), other)).filter(|(slips, _)| *slips <= most).min();
    found.map(|(_, other)| other)
}

/// Whether two letters beside each other changed their places, which is one slip.
fn swapped(a: &str, b: &str) -> bool {
    let at = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(0);
    let mut letters = a.as_bytes().to_vec();
    if a.len() == b.len() && at + 1 < letters.len() {
        letters.swap(at, at + 1);
    }
    letters == b.as_bytes()
}

/// How many letters have to be added, left out or changed.
fn distance(a: &str, b: &str) -> usize {
    if a != b && swapped(a, b) {
        return 1;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut before = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.bytes().enumerate() {
            let changed = before + usize::from(!x.eq_ignore_ascii_case(&y));
            before = row[j + 1];
            row[j + 1] = changed.min(before + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// For a type that does not exist. `own` are the structs of the module.
pub(crate) fn of_type<'n>(name: &str, own: impl Iterator<Item = &'n str>) -> String {
    let built_in = ["Int", "Bool", "Str", "Id", "Html", "Json", "Answer", "List", "Map", "Option", "Request"];
    end(known(TYPES, name).map(String::from).or_else(|| near(name, own.chain(built_in))))
}

/// For a function that does not exist. `own` are the functions of the module.
pub(crate) fn of_function<'n>(name: &str, own: impl Iterator<Item = &'n str>) -> String {
    let built_in = || Builtin::ALL.iter().map(|b| b.source_name()).filter(|n| !n.starts_with("fn."));
    let group = || {
        let (group, _) = name.split_once('.')?;
        let here = |n: &&str| n.split_once('.').is_some_and(|(g, _)| g == group);
        let all: Vec<&str> = built_in().filter(here).collect();
        (!all.is_empty()).then(|| format!("there are {}", all.join(", ")))
    };
    let known = known(FUNCTIONS, name).map(String::from);
    end(known.or_else(|| near(name, own.chain(built_in()))).or_else(group))
}

/// For `value.method(...)`, where `value` is a variable.
pub(crate) fn of_method(value: &str, method: &str) -> String {
    let advice = known(METHODS, method).unwrap_or("give it to a function: name(X)");
    format!("'{value}' is a value, and values have no methods; {}", advice.replace('X', value))
}

/// For a variable that is declared nowhere before. `own` are those that are.
pub(crate) fn of_variable<'n>(name: &str, own: impl Iterator<Item = &'n str>) -> String {
    end(known(VALUES, name).map(String::from).or_else(|| near(name, own)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advice_names_what_exists() {
        for (names, _) in FUNCTIONS {
            for name in *names {
                assert_eq!(Builtin::from_source(name), None, "Doom has {name} now, so this advice is wrong");
            }
        }
        for (_, advice) in [FUNCTIONS, METHODS, TYPES].into_iter().flatten() {
            for (at, _) in advice.match_indices('(') {
                let before = &advice[..at];
                let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
                let name = &before[before.rfind(|c| !word(c)).map_or(0, |i| i + 1)..];
                let other = matches!(name, "" | "some" | "net" | "secrets" | "name");
                assert!(other || Builtin::from_source(name).is_some(), "{name} in {advice}");
            }
        }
    }

    #[test]
    fn a_slip_is_found_and_nothing_else() {
        let own = || ["total", "names", "customer_name"].into_iter();
        assert_eq!(of_variable("totl", own()), "; did you mean total?");
        assert_eq!(of_variable("custmer_nam", own()), "; did you mean customer_name?");
        assert_eq!(of_variable("x", own()), "");
        assert_eq!(of_function("text.trimm", own()), "; did you mean text.trim?");
        assert_eq!(of_function("prnt", own()), "; did you mean print?");
        assert_eq!(of_variable("nmae", ["name"].into_iter()), "; did you mean name?");
        assert!(of_function("id.make", own()).starts_with("; there are id.new"));
        assert_eq!(of_type("Strr", own()), "; did you mean Str?");
        assert_eq!((distance("kitten", "sitting"), distance("", "ab"), distance("a", "a")), (3, 2, 0));
    }
}
