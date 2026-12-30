use rusqlite::{params, Connection};
fn main() -> rusqlite::Result<()> {
    let db = Connection::open_in_memory()?;
    db.execute("CREATE TABLE people (name TEXT PRIMARY KEY, age INTEGER)", [])?;
    let mut add = db.prepare("INSERT INTO people VALUES (?, ?)")?;
    for n in 0..10000i64 { add.execute(params![format!("person {n}"), n % 90])?; }
    let mut find = db.prepare("SELECT age FROM people WHERE name = ?")?;
    let mut sum = 0i64;
    for n in 0..10000i64 {
        for age in find.query_map([format!("person {n}")], |r| r.get::<_, i64>(0))? { sum += age?; }
    }
    println!("{sum}");
    Ok(())
}
