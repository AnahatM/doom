# NAME

A board on which everybody can leave a message.

```
doom dev --db board.sqlite
```

Then open <http://localhost:8080/>. After every change the program is checked, tested and started again.
Without `--db` the messages are gone when it ends.

| File | Holds |
| --- | --- |
| `src/main.doom` | the routes and the pages |
| `src/board.doom` | the messages in the database |
| `src/main_test.doom` | the tests |
| `vendor/ui/` | the [library for pages](https://github.com/doom-lang/doom/blob/main/docs/ui.md): `doom guide ui` |
| `Doomfile` | what the program may do |

`doom build` makes `NAME.doomed`, which `doom run NAME.doomed --db board.sqlite` runs. Coding agents begin with
[AGENTS.md](AGENTS.md).
