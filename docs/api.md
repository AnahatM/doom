# JSON, OpenAPI and tools for agents

After this page other programs can send your server JSON, and AI agents can use its functions as tools. Both get the rules that pages have, and the
types of the program say what they may send.

## A route that takes JSON

```
module orders
needs db, http.serve("8080"), secrets("CLIENT_KEY")

/// Adds an order.
route POST "/api/orders" guard(client) json => add

/// What a client orders.
struct NewOrder {
    /// The name of the product, such as "tea".
    item: Str,
    count: Int,
    note: Option[Str]
}
struct Order { id: Id, item: Str, count: Int }
struct Problem { error: Str }
struct Client { name: Str }

fn client(req: Request) -> Option[Str] {
    let mark = hmac(secret("CLIENT_KEY"), req.headers["authorization"] ?? "")
    for c in db.query[Client]("SELECT name FROM clients WHERE mark = {mark}") { return some(c.name) }
    return none
}

fn add(req: Request, user: Str, order: NewOrder) -> Answer {
    if order.count < 1 || order.count > 100 {
        return json.answer(422, Problem { error: "the count is 1 to 100" })
    }
    let id = id.new()
    db.exec("INSERT INTO orders (id, owner, item, count) VALUES ({id}, {user}, {order.item}, {order.count})")
    return json.answer(201, Order { id: id, item: order.item, count: order.count })
}

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS clients (mark TEXT PRIMARY KEY, name TEXT)")
    db.exec("CREATE TABLE IF NOT EXISTS orders (id TEXT PRIMARY KEY, owner TEXT, item TEXT, count INTEGER)")
}
```

`json` stands before the arrow, and the last parameter of the handler says which type the JSON has: a struct, a `List` or a `Map` of `Int`,
`Bool`, `Str`, `Id`, options, lists, maps and other structs. The handler runs only with a value of this type:

- A field of an `Option` may be left out or be `null`. Every other field has to be there.
- Nothing is converted. `"2"` is no number, `2.0` is no whole number, and `1` is not `true`.
- A field that the type does not have is refused, and so is one that stands there twice. So nobody sends `"is_admin": true` and wonders, or hopes,
  what became of it.
- A text has no control characters other than tab and line ends.
- What the type [promises](contracts.md) has to hold: with `keeps count >= 1 && count <= 100` below the struct, no other count gets in. `field` is empty then.

What does not fit is answered with status 400 before any code of yours runs. The answer says where and what was expected, and never what was sent:

```json
{ "status": 400, "title": "Bad Request", "field": "lines[1].cents", "expected": "a whole number" }
```

A body of another type, such as a form, gets status 415. The guard is asked first, so a stranger learns nothing about your types. `req.body` is
empty on such a route, because everything is in the value.

The value has the labels of a form: it is untrusted, a query with it needs `AND owner = {user}`, and a field named like a password is a secret.
For JSON of another server, or a body whose signature you check first, use `json.read` and `json.parse` with
[`req.body`](cookbook.md#receive-a-signed-webhook).

## Answers with a status

`json(x)` is an answer with status 200. `json.answer(status, x)` is one with another status:

| Status | Means |
| --- | --- |
| `200`, `201`, `202` | done, something new was made, it will be done later |
| `400`, `422` | the request makes no sense, or its values do not |
| `403`, `404`, `409`, `410` | not allowed, not there, it does not fit what is there now, no longer there |

The status is a number in the source or a constant, so no visitor chooses it, and [`doom api`](#a-description-for-other-programs) can list it. Programs
set no headers, so there is no 401 and no 302 here. `redirect` leads to another page, and Doom itself answers 401, 403, 405, 413, 415, 429 and 503.

## Say what it is

A line that begins with `///` describes what stands below it: the module, a route, a function, a parameter, a struct or a field, or a tool. It has to
stand on a line of its own. An editor shows it, and it becomes a part of the descriptions below. In a program with tools it is also a part of the
artifact, so write nothing there that others must not read.

## A description for other programs

~~~
doom api -o openapi.json
~~~

This writes the routes of the package as OpenAPI 3.1: addresses, parameters, the types of bodies and answers, who may call, and what `///` says.
Many tools make clients, pages and tests from such a file. Doom finds the types of the answers by following what each handler returns, and the
fields of an address or a form by the names that the handler reads.

It does not say everything: a guard is a key in the header that it reads, without the form of that key, such as `Bearer TOKEN`, and what a type
[promises](contracts.md) with `keeps` is not in it. Write both into a `///` line.

Nothing is served by itself. If others may read the description, put the file into a folder and give it a route:

~~~
route GET "/openapi.json" public => description

fn description(req: Request) -> Answer { return file("public/openapi.json") }
~~~

Requests that change something need an `Origin` header with the address of the server. Browsers send it by themselves, and other programs have to
add it. The description says so.

## Tools for agents

An agent such as a coding assistant can use functions of other programs, over the
[Model Context Protocol](https://modelcontextprotocol.io). A Doom program offers some of its functions like this:

```
module notes
needs db, http.serve("8080"), secrets("AGENT_KEY")

tools "/mcp"

/// Finds the notes that contain a word.
tool find_notes guard(client) reads => find

/// Writes down a new note.
tool add_note guard(client) => add

struct Note { id: Id, text: Str }
struct Client { name: Str }

fn client(req: Request) -> Option[Str] {
    let mark = hmac(secret("AGENT_KEY"), req.headers["authorization"] ?? "")
    for c in db.query[Client]("SELECT name FROM clients WHERE mark = {mark}") { return some(c.name) }
    return none
}

fn find(
    user: Str,
    /// A part of the text. Leave it out for all notes.
    word: Option[Str]
) -> Json {
    let part = word ?? ""
    let pattern = "%{part}%"
    return json(db.query[Note]("SELECT id, text FROM notes WHERE owner = {user} AND text LIKE {pattern}"))
}

fn add(user: Str, text: Str) -> Json {
    let id = id.new()
    db.exec("INSERT INTO notes (id, owner, text) VALUES ({id}, {user}, {text})")
    return json(Note { id: id, text: text })
}

fn main() {
    db.exec("CREATE TABLE IF NOT EXISTS clients (mark TEXT PRIMARY KEY, name TEXT)")
    db.exec("CREATE TABLE IF NOT EXISTS notes (id TEXT PRIMARY KEY, owner TEXT, text TEXT)")
}
```

`tools "/mcp"` names the address at which agents ask. Each `tool` has a name, says who may call it, and names a function:

- **The parameters of the function are the arguments.** Their names, types and `///` lines tell the agent what to send. What does not fit is answered
  with a sentence that the agent can read, such as `word: expected a string or null.`, and the function does not run.
- **Who may call** is `public`, or `guard(f)` with a function that looks at a token. With a guard the first parameter is `user: Str`, and queries
  need the owner as on a page (B035). `shared` works as on a route. `login` does not, because a cookie would come along with requests that another web
  site makes a browser send.
- **`reads`** says that the tool changes nothing. Agents may call such a tool without asking anybody, so the compiler and the machine hold it to
  that, like a GET route (B012, R020). Without the word the agent is told that the tool can change something.
- **`aside`** is for a tool that asks another server, such as an AI model, and changes nothing here. Nobody waits for it. [More about it](ai.md#in-a-server).
- **Several agents at once.** Tools that say `reads` are answered side by side, like pages. All others wait for each other and for the `POST` routes, so you
  never have to think about two changes at the same moment.
- **The answer** is a `Str`, a `Json`, or `json.answer(status, x)`. From 400 on the agent learns that it did not work. A page is no answer here.
- **A description is needed.** It stands above the tool, or above its function.

The template of `doom new NAME --api` has routes and tools with the same functions, and a way to give out tokens.

To try it without an agent, send what an agent sends:

```
curl http://localhost:8080/mcp -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
    -H "Accept: application/json, text/event-stream" -H "MCP-Protocol-Version: 2025-11-25" \
    -d '{"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "find_notes", "arguments": {"word": "tea"}}}'
```

### What the server does

| Danger | What Doom does |
| --- | --- |
| Another web site calls a tool from the browser of somebody | A request with an `Origin` or `Sec-Fetch-Site` of another site gets 403. Cookies never count, and no function sees them |
| A page gives its own name the address of your machine | 421, because `Host` has to be a name that the operator allows |
| A stranger looks around | Without a token there are only the public tools. If there are none, the answer to everything is 401 |
| A token is in an address or an argument, where logs keep it | Only the `Authorization` header counts |
| An agent sends arguments that were never meant | They are checked against the types, and are untrusted like a form |
| An agent calls a tool that shows a secret | It does not compile (B030), and the machine stops it (R030) |
| A call fails halfway | Its changes in the database are undone. The agent hears that it failed, and the operator why |
| Somebody wants to know afterwards who did it | The record has `tool.call` with the name of the tool and the caller, and never the arguments |

`doom review` lists the tools with all that agents are told about them. A new one, one that is open to more people and one that no longer only `reads`
are marked as wider, and so that nobody slips in an order for agents, another description is marked for a person to look at. Characters that nobody
sees do not compile in a `///`.

The server speaks version 2026-07-28 of the protocol, and 2025-11-25 and 2025-06-18 for older clients. Each request has one answer. There are no
sessions, no streams and no batches.

### What it does not do

- A description says what a tool is for, and an agent can still use it for something else, or be talked into it by a text that it read
  somewhere. Offer what you would let a stranger with this token do, and nothing more.
- What a tool gives back can hold text that other people wrote. The server tells the agent that it is data. A model may believe it all the same.
- Agents pay no attention to `readOnlyHint` if they do not want to. The word `reads` binds your program, not the agent.
- Tokens are your program's job. Make them with `random.bytes(32)`, and store only an `hmac` of them, as the template does. Doom does not speak OAuth.
