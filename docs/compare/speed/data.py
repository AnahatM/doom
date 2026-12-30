import sqlite3
db = sqlite3.connect(":memory:", isolation_level=None)
db.execute("CREATE TABLE people (name TEXT PRIMARY KEY, age INTEGER)")
for n in range(10000): db.execute("INSERT INTO people VALUES (?, ?)", (f"person {n}", n % 90))
total = 0
for n in range(10000):
    for (age,) in db.execute("SELECT age FROM people WHERE name = ?", (f"person {n}",)): total += age
print(total)
