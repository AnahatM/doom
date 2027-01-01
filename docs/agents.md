# Doom for coding agents

An agent writes code faster than a person can read it. In most languages somebody then has to find the one query that is joined from texts, or the
page that forgot to ask who is signed in. Doom refuses such programs, tells the agent why in a form that it can act on, and leaves the person a
short list: what may this program do, and what may it do now that it could not do before?

This page goes from nothing to a reviewed program. It is for whoever sets up an agent, and for the agent itself.

## Set up

Install the [command](getting-started.md). Then there are three ways, and they can be used together.

**A skill.** Agents that read [Agent Skills](https://agentskills.io) learn from [`skills/doom`](../skills/doom/SKILL.md) when to use Doom and how to
work. Copy the folder `skills/doom` to where your agent looks for skills.

**A server for the Model Context Protocol.** `doom mcp` gives an agent the tools without a shell. Most agents take a configuration like this one:

~~~json
{
  "mcpServers": {
    "doom": { "command": "doom", "args": ["mcp", "/path/to/project"] }
  }
}
~~~

The server runs on your own computer, as long as the agent runs. There is no account, no service and no network behind it. Without a path it serves the
folder that it was started in.

**A plain shell.** Put this into the file with instructions for your agent. `doom new` writes a longer one as `AGENTS.md`:

~~~
This project is written in Doom. Read `doom guide --short` before you change it. After each change run
`doom check --json` until "ok" is true, then `doom test --json` and `doom fmt`. Show me `doom review` at the end.
Never change [grants] in the Doomfile without asking me.
~~~

## Learn the language

`doom guide --short` is [the whole language on one page](short.md), in less than 3,000 words. An agent that reads it once writes most programs without
another look. `doom guide --search "words"` finds a section in all guides, and `doom explain B035` explains one code with a wrong and a right program.
All of it belongs to the version of the command, so it never describes another one, and needs no network.

[`skills/doom/exercises`](../skills/doom/exercises/README.md) has five small tasks with tests, to see how well an agent does.

## The loop

1. `doom new shop --web` makes a package that is right already, with tests. The others are `--login`, `--api` and `--tool`.
2. Write a feature.
3. `doom check --json` until `ok` is true.
4. `doom test --json`. One test shows that the feature works, and one that an attack fails.
5. `doom fmt`.
6. `doom review` for the person.

`doom dev` does steps 3 and 4 after every change and runs the program. The last good version keeps running while the next one has findings.

## Correct a finding

This function joins a statement from texts:

~~~
fn find(name: Str) -> Int {
    return len(db.query("SELECT name FROM products WHERE name = '" + name + "'"))
}
~~~

`doom check --json` says so, here without the parts that repeat:

~~~json { "ok": false, "findings": [ { "file": "shop.doom", "line": 5, "code": "B020", "message": "'db.query' requires a literal template so that code
and data stay separate; write one text at the call, with values in holes: db.query(\"... {value} ...\")", "edits": [ { "file": "shop.doom", "start": {
"line": 5, "column": 25 }, "end": { "line": 5, "column": 80 }, "old": "\"SELECT name FROM products WHERE name = '\" + name + \"'\"", "new": "\"SELECT
name FROM products WHERE name = '{name}'\"" } ] } ], "rules": { "B020": { "why": "...", "fix": "...", "example": { "wrong": "...", "right": "..." } }
} } ~~~

- All findings come at once, and `rules` has each broken rule once. Correct all of them before the next check.
- `message` is about this place, and often holds the text to write. `fix` and `example` are about the rule.
- A finding has `edits` if there is one right answer. `doom check --fix` makes these, checks again, and never leaves a finding that was not there before.
  `--dry-run` only shows them. [Tools](tools.md#repairs) lists what can be repaired.
- The other findings need a decision, and the program does not get past them in another way. No repair adds a permission.
- One finding can hide another. A statement that is joined from texts is not looked at any further until it is one text.

## What models get wrong

| Habit | In Doom |
| --- | --- |
| `xs.push(x)`, `name.trim()`, `xs.len()` | There are no methods, and values do not change: `xs = push(xs, x)`, `text.trim(name)`, `len(xs)` |
| `f"{a + b}"`, `"{len(xs)}"`, `"${name}"` | A hole holds a variable or a field, `"Hello {user.name}"`. Anything else gets a name first, and a `$` is printed |
| A last line without `return` | `return` on every way through a function with a result |
| `form["name"]` as a text, `null`, `unwrap()` | It is an Option: `form["name"] ?? ""`, or `let name = form["name"] else { return missing() }` |
| `match` in `match` for each thing that may be missing | One `let ... else { return ... }` after the other |
| `xs.map(f)`, `xs.filter(f)` | `[f(x) for x in xs if x.open]` |
| `match state { ... _ => }`, `"paid"` as a state | An `enum`, and an arm for every variant |
| A lock, a queue, or `UPDATE` tricks against two requests at once | Nothing. Changes run one after the other |
| `cron`, `setInterval`, a loop with `sleep` | `every "10m" => clean` or `daily "03:00" => report` beside the routes, with `fn clean() { ... }` |
| `price: Float` | Cents in an Int, read with `text.decimal(text, 2)` |
| `row["name"]` | `db.query[Row]("SELECT name ...")`, with a struct `Row` |
| A list of `<li>` in a Str, then put into a page | It is escaped again. Make a list of Html, `[html("<li>{t}</li>") for t in texts]`, and write `<ul>{items}</ul>` |
| `let must = if x { "required" } else { "" }`, `<input {must}>` | `<input required="{x}">` with a Bool, and `title="{hint}"` with an Option, which `none` leaves out |
| `"/orders/" + id`, `encodeURIComponent` | `href="/orders/{id}"` in the page, or `text.url("/orders/{id}")` for a function that takes the address |
| A page in one line with `\"` in every tag | A long text between `"""` |
| `LIKE '%{word}%'` | `let pattern = "%{word}%"`, then `LIKE {pattern}` |
| `id INTEGER PRIMARY KEY` | `id TEXT PRIMARY KEY`, `id.new()`, and the type `Id` |
| `if len(password) < 15` | A password decides nothing. `password.hash` refuses a short one, and `minlength` in the form tells the visitor |
| `if token == secret("TOKEN")` | `secret.equals(token, secret("TOKEN"))` |
| A query by id, for a person who is signed in | `WHERE id = {id} AND owner = {user}` |
| `needs` with everything that could be useful | Only what the module uses. The rest is B013 |
| More `[grants]` to get past B010 | Ask the person |

## Contracts

A type says that an amount is a number. A contract says which number. The [guide](contracts.md) explains them; for an agent they are a way to say what
it meant, and to have the machine check it.

```
module seats

fn book(taken: Int, wanted: Int) -> Int
    requires wanted > 0 && taken + wanted <= 50
    ensures result <= 50
{
    return taken + wanted
}

fn main() {
    let wanted = int(input("wanted"))
    print(book(12, wanted))
}
```

`doom prove --json` has an entry for each contract, calculation, division and index:

~~~json
{ "ok": true, "proved": 2, "checked": 1, "fails": 0,
  "proofs": [ { "file": "seats.doom", "line": 4, "function": "book", "kind": "requires", "found": "checked",
                "what": "wanted > 0 && taken + wanted <= 50",
                "why": "the call in line 12, in 'main', does not show it: too little is known about 'wanted'",
                "suggest": { "file": "seats.doom", "line": 12, "place": "around",
                             "write": "if wanted > 0 && 12 + wanted <= 50 { ... }" } } ] }
~~~

`checked` means that the program could still be stopped here. The call takes any number, so the caller has to ask first:

~~~
    if wanted > 0 && wanted <= 38 { print(book(12, wanted)) }
~~~

Now all three are `proved`. [Contracts](contracts.md) has the rest: ten patterns, conditions for loops and structs, and
[seven rules for agents](contracts.md#for-coding-agents). The most important one: never weaken a contract, or add a `requires` that the task does not state,
to get rid of a finding. `doom review` marks both as wider.

## A program that agents use

`doom mcp` is for writing programs. A program that you wrote can offer its own functions to agents, with `tools "/mcp"` and one line for each: see
[JSON, OpenAPI and tools for agents](api.md#tools-for-agents).

## Ask for a permission

`[grants]` in the `Doomfile` says what the package may do at most, and it belongs to a person. If a feature needs more, an agent stops and asks, for instance
like this:

> The module `rates` needs `net("https://api.example.com")` to read the exchange rates once an hour. It sends the name of the currency and nothing else.
> If that server is taken over, wrong rates are shown. May I add it to `[grants]` in the `Doomfile`?

With `doom approve` the person can sign the rules. A changed `Doomfile` then does not build until they sign again. A signature is made with a private key,
which no agent should be able to read.

## Review

`doom review` is what is left for a person to read. For one version it lists pages and who may open them, jobs that run by themselves, what each
module may do with the lines that do it, servers, secrets, every pattern of `expect`, contracts that are not proved, modules that others wrote, and
the rules of the `Doomfile`. With an older version it shows only the difference:

~~~ $ doom review ../before . shop 0.1.0 -> shop 0.2.0: 7 changed, 2 of them wider, and 1 for a person to look at WIDER permission module rates may
now use net("https://api.example.com"), in latest (src/rates.doom:2) WIDER rules [grants] in the Doomfile now allows net("https://api.example.com")
LOOK sql main.orders() runs SQL that is new: SELECT id, item FROM orders WHERE owner = ? OR item = 'gift'; before: SELECT id, item FROM orders WHERE
owner = ? (src/main.doom:24) page GET /rates is new, for login (src/main.doom:7) code main.orders() does something else now; it uses db
(src/main.doom:23) code main.rate() is new (src/main.doom:27) code rates.latest() is new; it uses net (src/rates.doom:4) ~~~

`WIDER` means that the program may do more than before. `LOOK` means that the permissions are the same and no rule says whether the change is right: here the page shows
orders of other people. In both cases the exit code is 4. A pipeline can then ask a person, and let every other change pass:

~~~
git worktree add ../before origin/main
doom review ../before . --markdown > review.md     # exit code 4: ask somebody
~~~

What cannot be shown to be narrower counts as wider. A review says what a program may do, and names each function whose code changed. It does not say
whether that code does what you wanted: a condition that is gone from a function is only a line with `code`. That is for tests, and for you.

## The tools of `doom mcp`

| Tool | Takes | Gives |
| --- | --- | --- |
| `check` | `path` or `source` | the document of `doom check --json` |
| `fix` | `path`, `dry_run` | the same, with `fixed` and `written` |
| `format` | `path` or `source`, `check` | the names of changed files, or the text |
| `test` | `path`, `runs`, `seed` | the document of `doom test --json` |
| `prove` | `path` or `source` | the document of `doom prove --json` |
| `explain` | `code` | one rule, or a list |
| `guide` | `topic` and `section`, or `search` | text |
| `review` | `path`, `old` | the document of `doom review --json` |

`path` is a folder with a `Doomfile` or a file. Files in a result are relative to its `folder`. The server speaks version 2026-07-28 of the protocol,
and 2025-11-25 and 2025-06-18 for older clients.

It reads and writes only below its folder, and does not follow a link or a path that leads out, also not to a key that the `Doomfile` names.
Characters that nobody sees are written as escapes in every answer. Only `fix` and `format` write. No tool builds, runs or deploys a program, or takes
a key; `test` runs programs without files, database, network and other programs of yours, and with invented secrets. Each call is a process of its own
with a time limit: 30 seconds, and 120 for tests. So a program that never ends, or that needs all memory, stops one call and not the server.

## What this does not do

- It does not make an agent right. A program without a known flaw can still do the wrong thing. Read its tests.
- It does not keep an agent from changing the `Doomfile`. `doom review` shows it, and an approval or a server with [its own rules](packages.md) prevents it.
- An agent that also has a shell can do everything that you can do there. Limits for the agent itself have to come from the agent, or from the system that it runs on.
- Text in a program, in the output of a test or in the answer of a server can try to talk to the agent. The tools mark none of it as an instruction, and the skill tells
  the agent to treat it as data. A model can still fall for it. The compiler cannot: whatever talked the agent into something, the program that comes
  out has the same rules, and a wider permission is in the review.
