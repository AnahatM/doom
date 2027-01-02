"""What Doom can do: a name, one sentence, the line of code that uses it, where more about it is, its picture (pictures.py), and how wide
its tile is, in twelfths of the page. A `wide` one has its words beside the picture. `live` and `contract` are small demos of rooms.py.

Each line of code stands like this in a guide or in a program of the site, and those are built by the tests. rooms.py stops the
build of the site if one is not there any more.
"""

FEATURES = [
    ("Security", "safe", "Five rules for every program. Nobody can switch them off.", [
        ("Labels on every value", "Text from outside is untrusted, a key is secret, and what is made from them is too. You never write a label.", 'let name = input("name")', "docs/language", "labels 8 wide"),
        ("Queries that cannot be injected", "Write the value into the text. It travels to the database apart from the statement.", 'db.query[Product]("SELECT name, cents FROM products WHERE name = {name}")', "docs/database", "query 4"),
        ("Permissions by name", "A module lists its files, servers and secrets, and gets nothing else.", 'needs fs.read("data/"), fs.write("out/")', "docs/language#capabilities", "files 4"),
        ("Keys that no program holds", "The machine adds the key to requests for one server. Your code never sees it.", 'needs net.key("https://api.example.com Authorization: Bearer <WEATHER_KEY>")', "docs/cookbook#call-an-api-with-a-key", "key 4"),
        ("Records that know their owner", "A query on a signed-in page that forgets who is signed in does not compile.", "WHERE owner = {user}", "docs/errors#b035", "owner 4"),
    ]),
    ("Web", "web", "Server, accounts, forms and live pages are in the language.", [
        ("Live pages without a script", "One word on the route, and the page follows what happens.", 'route GET "/" public live "10s" => home', "docs/web#pages-that-change-without-a-reload", "live 8 wide"),
        ("Accounts in one line", "Joining by e-mail, a second factor, lost passwords, a list of sessions.", 'login "/login" accounts second_factor mail "https://club.example.com" open => frame', "docs/accounts", "account 4"),
        ("Whole pages with ui", "Tables, forms, dialogs, tabs and charts in four themes, without HTML by hand.", "ui.table(head, rows)", "docs/ui", "ui 3"),
        ("Routes that say who may come in", "Public, signed in, or with a guard of your own. A route without an answer does not compile.", 'route GET "/tasks" guard(caller) => list', "docs/web", "doors 3"),
        ("Uploads and downloads", "The kind of a file is read from its first bytes. What the visitor says about it counts for nothing.", 'route POST "/pictures" public upload => add', "docs/web#uploads", "upload 3"),
        ("Jobs beside the routes", "No second program and no scheduler.", 'daily "03:00" => report', "docs/web#work-without-a-visitor", "clock 3"),
    ]),
    ("Data and APIs", "data", "A database, JSON with types, and tools for agents.", [
        ("SQLite inside", "Statements are tried on your tables before the program runs. A wrong column has a name and a line.", 'migrate "001 orders" {', "docs/database", "table 8 wide"),
        ("Tools for AI agents", "Your functions over the Model Context Protocol. A tool that says it reads cannot write.", "tool find_notes guard(caller) reads => find_notes", "docs/api#tools-for-agents", "agent 4"),
        ("JSON of a type", "What comes in is checked against a struct, and every field has its type.", "json.parse[Report](answer.body)", "docs/api", "typed 4"),
        ("OpenAPI by itself", "One command describes your routes for other programs.", "doom api app.doom", "docs/api#a-description-for-other-programs", "described 4"),
        ("Questions to AI models", "Answers as text or as a type. No secret gets into a question, and no answer becomes code.", "ai.ask(MODEL, 2000, TASK, letter)", "docs/ai", "model 4"),
    ]),
    ("Language", "language", "It reads like Rust, and it can prove what you promise.", [
        ("Contracts and proofs", "Say what must hold. Doom proves it while it builds, or the machine checks it on every call.", "requires amount <= balance", "docs/contracts", "contract 12 wide"),
        ("Looks like Rust", "Structs, enums, match and types. No lifetimes, no borrow checker, no null.", "enum State { Open, Paid(Int), Closed(Str, Int) }", "docs/language", "enum 4"),
        ("Tests with no effect outside", "No file, database or network is touched, and values are found for you.", "doom test", "docs/tools", "hundred 4"),
        ("Nothing is missing by surprise", "A value that may be missing is an Option, and the compiler asks what happens then.", 'let text = req.form["text"] ?? ""', "docs/language#what-may-be-missing", "missing 4"),
    ]),
    ("Work", "work", "From the first save to the server that runs.", [
        ("Save, and it runs", "Checks, tests and runs again after every change. The last good version stays up.", "doom dev", "docs/tools", "circle 8 wide"),
        ("Repairs", "Mistakes with one right answer are corrected for you. A repair never adds a permission.", "doom check --fix", "docs/tools#repairs", "repair 4"),
        ("Reviews", "What a program may do, and what became wider since the last version.", "doom review", "docs/agents#review", "review 4"),
        ("Signed and built again", "A server builds your package again from its source, adds its own limits and signs the result.", "doom deploy app.doompack --key server.doomkey", "docs/packages", "signed 8 wide"),
        ("Made to be run", "Health, numbers for Prometheus, a log in JSON, and a stop that lets requests finish.", "doom status", "docs/running", "health 8 wide"),
        ("Your editor", "Colours, errors while you type and proved contracts in VS Code, Neovim, Sublime Text and others.", "doom lsp", "docs/editors", "editor 4"),
    ]),
]
