# NAME

An API for tasks. Each client has a token and sees only its own tasks. Requests and answers are JSON, and AI agents
can use the same functions as tools.

The program needs a long random key, with which it recognises tokens. It stores no token, only a mark of it:

```
export DOOM_SECRET_TOKEN_KEY=$(openssl rand -hex 32)      # the same one at every start
doom build
doom run NAME.doomed --db api.sqlite --input client=ann
```

This makes a token for a new client `ann`, prints it once, and serves on port 8080. Without `--input client`
it only serves. For work on the program use `doom dev --db api.sqlite`.

```
API=http://localhost:8080
curl $API/tasks -H "Authorization: Bearer $TOKEN"
curl $API/tasks -H "Authorization: Bearer $TOKEN" -H "Origin: $API" \
    -H "Content-Type: application/json" -d '{"title": "Buy tea"}'
curl $API/tasks/ID -H "Authorization: Bearer $TOKEN" -H "Origin: $API" -X DELETE
```

What does not fit is answered with 400 and the place: `{"field":"title","expected":"a string",...}`.
`doom api -o openapi.json` describes all of this for other programs, in the OpenAPI format.

An agent finds the tools at `http://localhost:8080/mcp`, over the Model Context Protocol. For instance:

```
claude mcp add --transport http tasks http://localhost:8080/mcp --header "Authorization: Bearer $TOKEN"
```

A request that changes something has to name the server in `Origin`, as browsers do. Without it the answer is 403,
so no other web site can send one. A missing or wrong token is answered with 403 too.

| File | Holds |
| --- | --- |
| `src/main.doom` | the routes, the tools and the answers |
| `src/clients.doom` | which token belongs to which client |
| `src/tasks.doom` | the tasks, each with its owner |
| `src/main_test.doom` | the tests, also of what must not work |
| `Doomfile` | what the program may do |

Coding agents begin with [AGENTS.md](AGENTS.md).
