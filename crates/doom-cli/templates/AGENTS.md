# Working on NAME

This is a program in Doom, a language that refuses insecure programs. `doom guide --short` is the whole
language on one page. Read it before you change anything.

## The loop

1. Change the source in `src/`.
2. `doom check --json` finds everything that is wrong in the program, all at once. `doom test` does the same for
   the files with tests. Each finding has `message` and `fix`, and `rules` has a wrong and a right program for
   each code. `doom check --fix` makes the repairs that have one right answer. Repeat until `ok` is true.
3. Write what must hold as contracts, before the code: `requires`, `ensures`, `invariant`, `check`, `keeps`.
   `doom prove --json` says for each `checked` why it is not proved, with an example and a line to write.
4. `doom test --json` runs the tests in `src/*_test.doom` and tries every contract with many values.
5. `doom fmt`.
6. `doom review` shows what the program may do. With another version, `doom review OLD_FOLDER .` shows what
   became wider, and exits with 4 if something did. Show that list to a person.

`doom dev` does steps 2 and 4 after every change and runs the program. Without a shell, use the tools of
`doom mcp`, which have the same names.

## Rules that cannot be argued with

- An error is about the program. Change the program. Nothing switches a rule off.
- SQL, pages, patterns, program names and servers are literal text. Values go into `{holes}`.
- A module gets only what its `needs` lists, and only if `[grants]` in the `Doomfile` allows it.
- Behind a log-in or a guard, a query that uses the request also uses `{user}`, the second parameter.
- Keys and passwords come from `secret(...)`, never stand in the source, and are never written, printed, stored or sent.
- Tables change only with a new `migrate "..."` below the last one in `src/main.doom`. One that ran is never changed.
- Do not remove a contract or a test, or weaken one, to get past an error. Do not add a `requires` that the task
  does not state: it only moves the mistake to whoever calls. `doom review` marks all of this.

## Ask a person before you

- add to `[grants]`, `[dependencies]`, `[limits]` or `[trust]` in the `Doomfile`. Say which module needs what,
  for which feature, and what could go wrong,
- make a route `public`, or `shared` where a record belongs to one person, or write a wider pattern in `expect`,
- let data of a person go to somebody else or to an AI model with `personal.share`, or take away `second_factor` or `fresh`,
- use `doom add`, `doom approve`, `doom keygen` or a `*.doomkey` file. Approvals and keys belong to people.

## Tests

For each feature write one test that shows it works, and one that shows an attack failing: somebody else's
record, `../` in a name, `<script>` or a quote in a text. `fn r021_...()` passes if Doom stops it with R021.
Tests have a new database with the tables of the migrations, empty folders, and reach nothing outside. The
`[grants]` hold in them too, so test functions that take the text of a file instead of the file.
