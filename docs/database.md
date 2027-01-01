# Tables, queries and changes

After this page you can keep data, change your tables without losing any, and find wrong SQL before a visitor does. Every program with `needs db` has
one SQLite database. `doom run app.doomed --db app.sqlite` keeps it in a file; without `--db` it is in memory and gone at the end.

```
module shop
needs db

migrate "001 customers" {
    db.exec("CREATE TABLE customers (id TEXT PRIMARY KEY, name TEXT NOT NULL)")
}

migrate "002 emails" { db.exec("ALTER TABLE customers ADD COLUMN email TEXT NOT NULL DEFAULT ''") }

struct Customer { id: Id, name: Str, email: Str }

fn add(name: Str, email: Str) {
    let id = id.new()
    db.exec("INSERT INTO customers (id, name, email) VALUES ({id}, {name}, {email})")
}

fn named(word: Str) -> List[Customer] {
    let pattern = "%{word}%"
    return db.query[Customer]("SELECT id, name, email FROM customers WHERE name LIKE {pattern} ORDER BY name")
}

fn main() {
    add(input("name"), input("email"))
    for c in named(input("word")) { print("{c.name} {c.email}") }
}
```

A value in a hole is always a value and never a part of the statement. A struct has one field for each selected column, in this order. A column that can be
NULL needs an Option.

## Changing the tables

A `migrate` runs once for each database, in the order of the file, before `main` and before the first visitor. So a new database and one that is
years old end with the same tables.

- To change something, write a new `migrate` below the last one. **Never change, rename, remove or reorder one that ran**: the program would stop with
  [R046](errors.md#r046) and touch nothing. On your own computer you can also delete the file and begin again.
- Each one happens completely or not at all. If a statement fails, or the computer stops in the middle, the next start begins with this migration again.
- Two servers that start at the same time with one file do not run it twice.
- A migration holds only `db.exec("...")` with a literal text. Rows that need a value from outside belong into `main`, also many:
  ten thousand `db.exec` in a loop take a fraction of a second. If the program is stopped, what it changed before stays.
- A new column of a table with rows needs a value for them: `NOT NULL DEFAULT ''`, or no `NOT NULL` and an Option in the struct.
- They stand in the module that is run, which needs `db` for this. The statements can stay in the modules that own the tables.

SQLite cannot change every property of a column. Make a new table, copy, and change the names, all in one migration:

```
module shop
needs db

migrate "001 orders" { db.exec("CREATE TABLE orders (id TEXT PRIMARY KEY, cents TEXT)") }

migrate "002 cents are a number" {
    db.exec("CREATE TABLE new_orders (id TEXT PRIMARY KEY, cents INTEGER NOT NULL)")
    db.exec("INSERT INTO new_orders (id, cents) SELECT id, coalesce(cents, 0) FROM orders")
    db.exec("DROP TABLE orders")
    db.exec("ALTER TABLE new_orders RENAME TO orders")
}

struct Order { id: Id, cents: Int }

fn main() {
    for o in db.query[Order]("SELECT id, cents FROM orders") { print(o.cents) }
}
```

A program from before with `CREATE TABLE IF NOT EXISTS` in `main` moves these statements into a first migration as they are, with the `IF NOT EXISTS`. Where
the tables are there already, it only writes down that this migration ran.

Tests need nothing: each test has a new database, on which the migrations of the program have run.

## Mistakes are found before a visitor finds them

`doom check` knows the tables from the migrations, or else from the `CREATE TABLE` statements of the program, and tries every statement on them. Nothing of the program
runs.

```
src/main.doom:24: error[B046]: no column 'nmae' in customers; did you mean 'name'?
src/main.doom:31: error[B046]: this query gives 2 columns, and the struct has 3 fields
src/main.doom:40: note: 'email' of customers can be NULL, and 'email' cannot hold that: line 8 adds it to rows that are there already; make the field an Option, or the column NOT NULL
```

It also finds what the machine never allows: a `?` where a `{hole}` belongs, `db.query` with a statement that writes, `VACUUM` (use `doom db backup`),
and rows of an FTS5 table.

An `error` is certain to fail, and a `note` only can. `doom build` shows the first as a warning and still builds, because the machine refuses the
statement too. If another program makes some of the tables, name a database that has them: `doom check --db app.sqlite`. A program that renames or
drops tables outside of a migration cannot be followed, so its statements are not checked, and a note says so.

## On a server

`doom deploy` tries the new migrations and every statement on empty tables of the same form as those of the server, and changes nothing. `doom review OLD NEW` lists new
migrations, and marks those that delete or rewrite something: a person should agree to these. Before a deployment that has one, copy the database:

```
doom db status
doom db backup before-002.sqlite
```

`status` lists what ran and what waits. `backup` works while the server goes on, and never replaces a file. Beside a `Deployfile` both use its database;
elsewhere give `--db app.sqlite`. To go back, stop the server, put the copy in the place of the database, and start the old program.

What ran is in the table `_doom_migrations`. No program can read or change it. Another tool that opens the file can, so it is no protection
from somebody who has the file.
