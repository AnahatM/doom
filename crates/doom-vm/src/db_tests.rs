//! Two connections to one database (SPEC.md section 14.3): one makes the changes, and one only reads.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::tests::Dir;

fn both(dir: &Dir) -> (Db, Db) {
    let path = dir.0.join("app.db");
    let mut db = Db::open(Some(&path)).unwrap();
    assert!(db.beside_readers().unwrap());
    db.make("CREATE TABLE t (k TEXT PRIMARY KEY, v TEXT)").unwrap();
    db.make("INSERT INTO t VALUES ('7', 'x')").unwrap();
    (db, Db::reader(&path).unwrap())
}

/// The rows as text and whether any of them shows the number of a record, as one request sees them.
fn ask(db: &Db, sql: &str, params: &[&Value]) -> Res<(String, bool)> {
    let heap = Heap::new();
    db.begin()?;
    let found = db.query(&heap, &mut { limits::FUEL }, sql, params, None);
    db.commit()?;
    let found = found?;
    Ok((found.text_form(false)?, found.deep().number()))
}

#[test]
fn a_reader_cannot_change_anything() {
    let dir = Dir::new("db-reader");
    let (_db, reader) = both(&dir);
    for sql in [
        "INSERT INTO t VALUES ('8', 'y')",
        "CREATE TABLE u (a TEXT)",
        "CREATE TEMP TABLE u (a TEXT)",
        "DELETE FROM t",
    ] {
        reader.begin().unwrap();
        assert_eq!(reader.exec(&mut { limits::FUEL }, sql, &[]).unwrap_err().code, "R050", "{sql}");
        reader.undo().unwrap();
    }
    assert!(Db::open(None).unwrap().beside_readers().is_ok_and(|can| !can));
}

#[test]
fn a_reader_sees_one_state_to_the_end() {
    let dir = Dir::new("db-state");
    let (db, reader) = both(&dir);
    let look = || {
        let heap = Heap::new();
        let found = reader.query(&heap, &mut { limits::FUEL }, "SELECT v FROM t ORDER BY k", &[], None);
        found.unwrap().text_form(false).unwrap()
    };
    // From the beginning, and not only from the first look at a table.
    reader.begin().unwrap();
    db.make("UPDATE t SET v = 'y'").unwrap();
    assert_eq!(look(), "[[x]]");
    db.make("DROP TABLE t").unwrap();
    assert_eq!(look(), "[[x]]");
    reader.commit().unwrap();
    reader.begin().unwrap();
    assert!(reader.query(&Heap::new(), &mut { limits::FUEL }, "SELECT v FROM t", &[], None).is_err());
    reader.undo().unwrap();
}

/// Whether a column numbers the records is known from the table. If the other connection makes another
/// table of this name, what was known, and the statements that were ready, must not be used once more.
#[test]
fn a_table_that_numbers_its_records_is_noticed_at_once() {
    let dir = Dir::new("db-numbers");
    let (db, reader) = both(&dir);
    let heap = Heap::new();
    let visitor = heap.str("7".into(), Label::U.join(Label::VISITOR)).unwrap();
    for _ in 0..3 {
        for _ in 0..2 {
            assert_eq!(ask(&reader, "SELECT k, v FROM t", &[]).unwrap(), ("[[7, x]]".into(), false));
            assert_eq!(ask(&reader, "SELECT v FROM t WHERE k = ?", &[&visitor]).unwrap().0, "[[x]]");
        }
        db.make("DROP TABLE t").unwrap();
        db.make("CREATE TABLE t (k INTEGER PRIMARY KEY, v TEXT)").unwrap();
        db.make("INSERT INTO t VALUES (7, 'x')").unwrap();
        for _ in 0..2 {
            assert_eq!(ask(&reader, "SELECT v FROM t WHERE k = ?", &[&visitor]), Err(NUMBERED));
            reader.undo().unwrap();
            assert_eq!(ask(&reader, "SELECT k, v FROM t", &[]).unwrap(), ("[[7, x]]".into(), true));
        }
        db.make("DROP TABLE t").unwrap();
        db.make("CREATE TABLE t (k TEXT PRIMARY KEY, v TEXT)").unwrap();
        db.make("INSERT INTO t VALUES ('7', 'x')").unwrap();
    }
}

/// While somebody always reads, the changes could pile up beside the database for ever.
#[test]
fn changes_do_not_pile_up() {
    let dir = Dir::new("db-pile");
    let (db, _) = both(&dir);
    let path = dir.0.join("app.db");
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                let reader = Db::reader(&path).unwrap();
                while !stop.load(Ordering::Relaxed) {
                    ask(&reader, "SELECT count(*), sum(length(v)) FROM t", &[]).unwrap();
                }
            });
        }
        let large = "x".repeat(4_000);
        for n in 0..1_500 {
            db.most.set(db.most.get().min(300));
            db.begin().unwrap();
            let v = Heap::new().str(format!("{n}{large}"), Label::NONE).unwrap();
            db.exec(&mut { limits::FUEL }, "INSERT INTO t VALUES (?, ?)", &[&v, &v]).unwrap();
            db.commit().unwrap();
        }
        stop.store(true, Ordering::Relaxed);
    });
    // 1,500 changes of at least three pages each are more than 18 MB.
    let beside = std::fs::metadata(dir.0.join("app.db-wal")).unwrap().len();
    assert!(beside < 6_000_000, "{beside}");
}

/// A copy reads for as long as it takes, and no change waits for its end. Only the switch to the log does, once,
/// because the old kind of journal cannot do that.
#[test]
fn a_copy_keeps_no_change_waiting() {
    let dir = Dir::new("long-copy");
    let path = dir.0.join("app.db");
    let make = "CREATE TABLE a (n INTEGER); INSERT INTO a VALUES (1)";
    rusqlite::Connection::open(&path).unwrap().execute_batch(make).unwrap();
    let copy = rusqlite::Connection::open(&path).unwrap();
    let change = |db: &Db| db.exec(&mut { limits::FUEL }, "UPDATE a SET n = n + 1", &[]).map(drop);
    let begin = || copy.execute_batch("BEGIN; SELECT n FROM a").unwrap();
    begin();
    std::thread::scope(|s| {
        let done = s.spawn(|| change(&Db::open(Some(&path)).unwrap()));
        // Longer than a server lets anybody wait.
        std::thread::sleep(PATIENCE + PATIENCE / 5);
        assert!(!done.is_finished());
        copy.execute_batch("COMMIT").unwrap();
        done.join().unwrap().unwrap();
    });
    // From now on nobody waits, neither in a program nor in a server.
    begin();
    change(&Db::open(Some(&path)).unwrap()).unwrap();
    let mut server = Db::open(Some(&path)).unwrap();
    assert!(server.beside_readers().unwrap());
    change(&server).unwrap();
    assert_eq!(copy.query_row("SELECT n FROM a", [], |row| row.get::<_, i64>(0)).unwrap(), 2);
    copy.execute_batch("COMMIT").unwrap();
    assert_eq!(copy.query_row("SELECT n FROM a", [], |row| row.get::<_, i64>(0)).unwrap(), 4);
}

/// How long this connection waits for another program, in milliseconds.
fn waits(db: &Db) -> i64 {
    db.ours(|conn| conn.pragma_query_value(None, "busy_timeout", |row| row.get(0))).unwrap()
}

#[test]
fn a_server_waits_less_than_a_program() {
    let dir = Dir::new("db-waits");
    let path = dir.0.join("app.db");
    let mut db = Db::open(Some(&path)).unwrap();
    assert_eq!(waits(&db), LONGER.as_millis() as i64);
    assert!(db.beside_readers().unwrap());
    assert_eq!(waits(&db), PATIENCE.as_millis() as i64);
    assert_eq!(waits(&Db::reader(&path).unwrap()), PATIENCE.as_millis() as i64);
    // After whatever waited longer or not as long, it is the same again.
    db.lock().unwrap();
    db.undo().unwrap();
    assert_eq!(waits(&db), PATIENCE.as_millis() as i64);
    db.beside.store(TOO_MANY + 1, Ordering::Relaxed);
    db.tidy();
    assert_eq!(waits(&db), PATIENCE.as_millis() as i64);
    // A private database cannot take all the memory of the computer.
    let private = Db::open(None).unwrap();
    let most: i64 =
        private.ours(|conn| conn.pragma_query_value(None, "max_page_count", |row| row.get(0))).unwrap();
    assert_eq!(most, MAX_MEMORY_PAGES);
}

/// Somebody who only opens a file does not see that it is no database.
#[test]
fn a_broken_database_gives_no_answer() {
    let dir = Dir::new("db-broken");
    let path = dir.0.join("app.db");
    let make = "CREATE TABLE a (n INTEGER); INSERT INTO a VALUES (1)";
    rusqlite::Connection::open(&path).unwrap().execute_batch(make).unwrap();
    assert!(Db::answers(&path));
    std::fs::write(&path, "this is no database, and it is long enough to look like one".repeat(200)).unwrap();
    assert!(!Db::answers(&path));
    // Nor is one that somebody else keeps to themselves, and nobody waits long for that.
    std::fs::remove_file(&path).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch(make).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let begun = Instant::now();
    assert!(!Db::answers(&path));
    assert!(begun.elapsed() < PATIENCE);
}

#[test]
fn a_statement_with_too_many_names_is_refused_before_it_is_read() {
    let db = Db::open(None).unwrap();
    db.make("CREATE TABLE v0 (a TEXT)").unwrap();
    for i in 1..=16 {
        db.make(&format!("CREATE VIEW v{i} AS SELECT x.a FROM v{0} x, v{0} y", i - 1)).unwrap();
    }
    let look = |sql: &str| db.query(&Heap::new(), &mut { u64::MAX }, sql, &[], None).map(drop);
    let why = look("SELECT a FROM v16").unwrap_err();
    assert!(why.code == "R050" && why.msg.contains("once each view"), "{why:?}");
    assert!(look("SELECT a FROM v5").is_ok());
    // The columns of such a view are not asked for either.
    let named: Vec<String> = db.columns().unwrap().into_iter().map(|c| c.table).collect();
    assert!(named.contains(&"v5".to_string()) && !named.contains(&"v16".to_string()), "{named:?}");
}

/// To know what the names of the tables stand for has to be paid too, after each change of them.
#[test]
fn many_tables_cost_more_after_a_change() {
    let db = Db::open(None).unwrap();
    let columns: Vec<String> = (0..50).map(|n| format!("a_column_with_a_long_name_{n} TEXT")).collect();
    for i in 0..60 {
        db.make(&format!("CREATE TABLE t{i} ({})", columns.join(", "))).unwrap();
    }
    db.forget();
    let cost = |sql: &str| {
        let mut fuel = 10_000_000;
        db.exec(&mut fuel, sql, &[]).unwrap();
        10_000_000 - fuel
    };
    let (first, second) = (cost("DELETE FROM t1"), cost("DELETE FROM t2"));
    assert!(first > second + 5_000, "{first} {second}");
}

/// Only the value that is compared with the number of a record counts, and not another one beside it.
#[test]
fn a_number_from_a_visitor_can_stand_beside_a_record() {
    let db = Db::open(None).unwrap();
    db.make("CREATE TABLE t (id TEXT PRIMARY KEY, n INTEGER)").unwrap();
    let h = Heap::new();
    let (visitor, own) = (Value::int(7, Label::VISITOR), h.str("a".into(), Label::NONE).unwrap());
    let ask = |sql: &str, params: &[&Value]| {
        db.query(&h, &mut { limits::FUEL }, sql, params, None).err().map(|d| d.code)
    };
    assert_eq!(ask("SELECT n FROM t WHERE n = ? AND id = ?", &[&visitor, &own]), None);
    assert_eq!(ask("SELECT n FROM t WHERE n = ? AND id = ?", &[&own, &visitor]), Some("R041"));
}

/// What was gathered and cannot be kept is gone, and the program goes on without it.
#[test]
fn what_cannot_be_kept_is_undone() {
    let dir = Dir::new("db-gathered");
    let mut db = Db::open(Some(&dir.0.join("app.db"))).unwrap();
    db.make("CREATE TABLE t (n INTEGER)").unwrap();
    let insert = "INSERT INTO t VALUES (1)";
    let count = |db: &Db| ask(db, "SELECT count(*) FROM t", &[]).unwrap().0;
    db.gather(insert).unwrap();
    db.exec(&mut { limits::FUEL }, insert, &[]).unwrap();
    // As if the disk were full just then.
    db.conn.commit_hook(Some(|| true)).unwrap();
    assert_eq!(db.keep().unwrap_err().code, "R050");
    db.conn.commit_hook(None::<fn() -> bool>).unwrap();
    assert!(db.conn.is_autocommit());
    assert_eq!(count(&db), "[[0]]");
    db.gather(insert).unwrap();
    db.exec(&mut { limits::FUEL }, insert, &[]).unwrap();
    db.keep().unwrap();
    assert_eq!(count(&db), "[[1]]");
}

/// A copy waits for a gap, longer than a server would.
#[test]
fn a_copy_waits_for_whoever_writes() {
    let dir = Dir::new("db-copy-waits");
    let (path, to) = (dir.0.join("app.db"), dir.0.join("copy.db"));
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("CREATE TABLE a (n INTEGER); BEGIN EXCLUSIVE").unwrap();
    std::fs::write(&to, "").unwrap();
    std::thread::scope(|s| {
        let copy = s.spawn(|| backup(&path, &to));
        std::thread::sleep(PATIENCE + PATIENCE / 5);
        assert!(!copy.is_finished());
        other.execute_batch("COMMIT").unwrap();
        assert_eq!(copy.join().unwrap(), Ok(()));
    });
}

/// The engine keeps a change open that it could not finish, because somebody else still reads. The next one must not
/// take it along.
#[test]
fn what_cannot_be_kept_now_does_not_come_later() {
    let dir = Dir::new("db-open-change");
    let path = dir.0.join("app.db");
    let db = Db::open(Some(&path)).unwrap();
    db.make("CREATE TABLE t (n INTEGER)").unwrap();
    let insert = "INSERT INTO t VALUES (1)";
    db.conn.busy_timeout(Duration::from_millis(20)).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN; SELECT * FROM t").unwrap();
    db.gather(insert).unwrap();
    db.exec(&mut { limits::FUEL }, insert, &[]).unwrap();
    assert!(db.keep().is_err());
    assert!(db.conn.is_autocommit());
    other.execute_batch("COMMIT").unwrap();
    assert_eq!(ask(&db, "SELECT count(*) FROM t", &[]).unwrap().0, "[[0]]");
}
