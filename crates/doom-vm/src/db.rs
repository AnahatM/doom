//! The SQLite connection (SPEC.md section 8, "Database").
//!
//! The `db` capability covers one database. SQL that would reach another file, change how the
//! engine behaves or leave a transaction open is refused, whoever wrote it.

use crate::builtins::NUMBERED;
use crate::doom::{doom, Doom, Res, FUEL};
use crate::value::{Data, Heap, Label, Value};
use doom_code::id::{self, names_record};
use doom_code::limits;
use doom_code::migration::{names_reserved, reserved};
use doom_code::sql::{compared, numbers_records, shown, Shown, Sizes};
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization, Wal};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Batch, Connection, OpenFlags, Statement, StatementStatus};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[path = "db_accounts.rs"]
mod accounts;
#[path = "db_price.rs"]
mod price;
use price::TOO_MANY_NAMES;
#[path = "db_record.rs"]
mod record;
#[path = "db_rehearsal.rs"]
mod rehearsal;
pub(crate) use accounts::{Kept, Link};
pub use record::{backup, migrated, status};
pub(crate) use rehearsal::refused;

const REJECTED: Doom = doom("R050", "database rejected the statement");
/// Engine steps that cost one unit of fuel.
const STEPS_PER_FUEL: i32 = 100;
/// Pages an in-memory database may hold: 512 MiB at the default page size.
const MAX_MEMORY_PAGES: i64 = 131_072;

pub(crate) struct Db {
    conn: Connection,
    fuel: Arc<AtomicU64>,
    /// Whether the runtime itself begins or ends a transaction, which no program may do.
    ours: Arc<AtomicBool>,
    /// What is known about statements that ran before and are kept ready.
    known: RefCell<HashMap<String, Known>>,
    /// How much a name in a statement stands for, as long as the tables are what they were.
    sizes: RefCell<Option<Rc<Sizes>>>,
    /// For a connection beside the one that makes the changes, the version of the tables that it saw last.
    seen: Option<Cell<i64>>,
    /// Pages of changes that still stand beside the database, for those who read an older state.
    beside: Arc<AtomicI32>,
    /// How many of them are too many.
    most: Cell<i32>,
    /// How long a statement waits for another program.
    patience: Duration,
    /// Whether this connection has asked for a write-ahead log.
    logs: Cell<bool>,
    /// Since when changes of `main` wait to be kept together.
    gathered: Cell<Option<Instant>>,
}

/// So long `main` gathers changes at most. Meanwhile no other program can change anything.
const GATHERS: Duration = Duration::from_millis(100);
/// Then others have so long to come in. They ask only every so often, and would hardly ever hit a shorter gap.
const GAP: Duration = Duration::from_millis(10);

/// After so many pages of changes they are moved into the database, as far as nobody reads what they replace.
const MOVED: i32 = 1_000;
/// After so many, the next change waits a moment for whoever reads, or else there might never be an end.
const TOO_MANY: i32 = 10_000;
const MOMENT: Duration = Duration::from_millis(200);
/// How long a statement waits for another program that uses the database.
const PATIENCE: Duration = Duration::from_secs(5);
/// The same where nobody waits for an answer: before a server serves, in a program that is none, and for a copy.
/// Only where there is no write-ahead log do these keep each other waiting.
const LONGER: Duration = Duration::from_secs(120);

/// Statements that are kept ready, and the longest that is worth it.
const MOST_KNOWN: usize = 64;
const LONGEST_KNOWN: usize = 4_096;

/// What a statement needs to run again without being read again. It passed every check that depends on
/// its text alone. All of this ends as soon as anything could have changed the tables.
#[derive(Clone)]
struct Known {
    /// The steps of the engine for preparing it. Each run pays them, as if the statement had been read again.
    price: u64,
    /// For a query, which columns could hold whole numbers and which of them refer to records.
    columns: Option<(Vec<bool>, Vec<Record>)>,
}

/// What a column of a typed query must hold.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Column {
    kind: Kind,
    /// NULL is `none` and anything else is `some(...)`.
    optional: bool,
}

#[derive(Debug, Clone, Copy)]
enum Kind {
    Int,
    Str,
    Id,
    Bool,
}

impl Column {
    pub fn parse(s: &str) -> Option<Column> {
        let (name, optional) = s.strip_suffix('?').map_or((s, false), |name| (name, true));
        let kind = match name {
            "Int" => Kind::Int,
            "Str" => Kind::Str,
            "Id" => Kind::Id,
            "Bool" => Kind::Bool,
            _ => return None,
        };
        Some(Column { kind, optional })
    }

    fn read(self, heap: &Heap, cell: ValueRef, record: Record) -> Res<Value> {
        let value = match (self.kind, cell) {
            (_, ValueRef::Null) if self.optional => return heap.list(Vec::new(), Label::U),
            (Kind::Int, ValueRef::Integer(n)) => Value::int(n, record.label(true)),
            (Kind::Bool, ValueRef::Integer(n @ (0 | 1))) => Value::bool(n == 1, Label::U),
            (Kind::Str, ValueRef::Text(t)) => str(heap, t, record)?,
            (Kind::Id, ValueRef::Text(t)) => {
                let text = str(heap, t, Record::No)?;
                if !text.as_text().is_some_and(|t| id::valid(t.as_str())) {
                    return Err(doom(
                        "R004",
                        "a column of type Id holds something that is not a random UUID",
                    ));
                }
                text
            }
            _ => return Err(doom("R004", "a column does not have the type the program states")),
        };
        if self.optional {
            heap.list(vec![value], Label::U)
        } else {
            Ok(value)
        }
    }
}

/// Whether a column of a result refers to records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Record {
    No,
    /// It does, so a number in it is the number of a record.
    Yes,
    /// It is calculated from one that does, so anything in it can hold such a number.
    Within,
}

impl Record {
    fn label(self, number: bool) -> Label {
        if self == Record::Within || (self == Record::Yes && number) {
            Label::U.join(Label::NUMBER)
        } else {
            Label::U
        }
    }
}

fn str(heap: &Heap, t: &[u8], record: Record) -> Res<Value> {
    let text = std::str::from_utf8(t).map_err(|_| REJECTED)?;
    heap.str(text.into(), record.label(id::counts(text)))
}

/// A cell of an untyped query.
fn untyped(heap: &Heap, cell: ValueRef, record: Record) -> Res<Value> {
    match cell {
        ValueRef::Integer(n) => Ok(Value::int(n, record.label(true))),
        ValueRef::Null => heap.str(String::new(), Label::U),
        ValueRef::Text(t) => str(heap, t, record),
        ValueRef::Real(_) | ValueRef::Blob(_) => Err(doom("R004", "REAL and BLOB columns are not supported")),
    }
}

/// The table that something is done to, or the name that something new gets.
fn touched<'a>(action: &AuthAction<'a>) -> Option<&'a str> {
    match *action {
        AuthAction::Read { table_name, .. }
        | AuthAction::Insert { table_name }
        | AuthAction::Update { table_name, .. }
        | AuthAction::Delete { table_name }
        | AuthAction::CreateTable { table_name }
        | AuthAction::CreateTempTable { table_name }
        | AuthAction::CreateVtable { table_name, .. }
        | AuthAction::DropTable { table_name }
        | AuthAction::DropTempTable { table_name }
        | AuthAction::DropVtable { table_name, .. }
        | AuthAction::AlterTable { table_name, .. }
        | AuthAction::CreateIndex { table_name, .. }
        | AuthAction::CreateTempIndex { table_name, .. }
        | AuthAction::DropIndex { table_name, .. }
        | AuthAction::DropTempIndex { table_name, .. }
        | AuthAction::CreateTrigger { table_name, .. }
        | AuthAction::CreateTempTrigger { table_name, .. }
        | AuthAction::DropTrigger { table_name, .. }
        | AuthAction::DropTempTrigger { table_name, .. }
        | AuthAction::Analyze { table_name } => Some(table_name),
        AuthAction::CreateView { view_name }
        | AuthAction::CreateTempView { view_name }
        | AuthAction::DropView { view_name }
        | AuthAction::DropTempView { view_name } => Some(view_name),
        _ => None,
    }
}

fn allow(cx: AuthContext, ours: &AtomicBool) -> Authorization {
    if touched(&cx.action).is_some_and(names_reserved) && !ours.load(Ordering::Relaxed) {
        return Authorization::Deny;
    }
    match cx.action {
        AuthAction::Transaction { .. } | AuthAction::Pragma { .. } if ours.load(Ordering::Relaxed) => {
            Authorization::Allow
        }
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Pragma { .. }
        | AuthAction::Transaction { .. }
        | AuthAction::Savepoint { .. } => Authorization::Deny,
        AuthAction::Function { function_name } if function_name.eq_ignore_ascii_case("load_extension") => {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }
}

impl Db {
    /// Opens the database at `path`, or a private one in memory.
    pub fn open(path: Option<&Path>) -> Res<Db> {
        Self::connect(path, false).map_err(|_| doom("R050", "database could not be opened"))
    }

    /// Opens the database for a machine that only reads, beside the one that makes the changes. The engine
    /// itself refuses every change on this connection.
    pub fn reader(path: &Path) -> Res<Db> {
        Self::connect(Some(path), true).map_err(|_| doom("R050", "database could not be opened"))
    }

    fn connect(path: Option<&Path>, reader: bool) -> rusqlite::Result<Db> {
        let mut conn = match path {
            Some(p) if reader => {
                let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
                let conn = Connection::open_with_flags(p, flags)?;
                conn.pragma_update(None, "query_only", true)?;
                conn
            }
            // No URI flag: the operator's path is a path, whatever it looks like.
            Some(p) => {
                let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
                    | OpenFlags::SQLITE_OPEN_CREATE
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX;
                Connection::open_with_flags(p, flags)?
            }
            None => {
                let conn = Connection::open_in_memory()?;
                conn.pragma_update(None, "max_page_count", MAX_MEMORY_PAGES)?;
                conn
            }
        };
        conn.busy_timeout(if reader { PATIENCE } else { LONGER })?;
        conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
        conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, (limits::TEXT * 4) as i32)?;
        let ours = Arc::new(AtomicBool::new(false));
        let runtime = ours.clone();
        conn.authorizer(Some(move |cx: AuthContext<'_>| allow(cx, &runtime)))?;
        let fuel = Arc::new(AtomicU64::new(0));
        let left = fuel.clone();
        // SQLite calls this on the thread that runs the statement, so nothing changes the count in between.
        let burn = move || match left.load(Ordering::Relaxed).checked_sub(1) {
            Some(f) => {
                left.store(f, Ordering::Relaxed);
                false
            }
            None => true,
        };
        conn.progress_handler(STEPS_PER_FUEL, Some(burn))?;
        // No version of the tables is negative.
        let seen = reader.then(|| Cell::new(-1));
        Ok(Db { fuel, ours, seen, ..Db::plain(conn) })
    }

    /// Writes changes beside the database from now on, and says whether that is possible. Else whoever reads, such as
    /// a copy, stops every change until it has ended.
    fn log(&self) -> bool {
        self.logs.set(true);
        self.ours.store(true, Ordering::Relaxed);
        self.fuel.store(u64::MAX, Ordering::Relaxed);
        let mode = self.conn.pragma_update_and_check(None, "journal_mode", "wal", |row| row.get(0));
        self.ours.store(false, Ordering::Relaxed);
        mode.is_ok_and(|mode: String| mode == "wal")
    }

    /// The same before the first change. A program that only reads leaves the file as it is.
    fn before_a_change(&self) {
        if !self.logs.get() && self.conn.is_autocommit() {
            // Without a log, the change waits for whoever reads.
            self.log();
        }
    }

    /// Lets other connections read while this one makes changes. Returns whether the database can do that: a
    /// private one cannot, and neither can one on some network drives.
    pub fn beside_readers(&mut self) -> Res<bool> {
        let beside = self.log();
        // From here on, somebody waits for each answer.
        self.patience = PATIENCE;
        self.conn.busy_timeout(PATIENCE).map_err(|_| doom("R050", "database could not be opened"))?;
        if !beside {
            return Ok(false);
        }
        let beside = self.beside.clone();
        let tidy = move |wal: &mut Wal, pages: i32| {
            beside.store(pages, Ordering::Relaxed);
            if pages >= MOVED {
                // The changes are kept already. If moving them fails, the next change tries again.
                let _ = wal.checkpoint();
            }
            Ok(())
        };
        self.conn.wal_hook(Some(tidy)).map_err(|_| doom("R050", "database could not be opened"))?;
        Ok(true)
    }

    /// Whether the database can be read now. This opens it again, so a file that is gone or broken is noticed.
    pub fn answers(path: &Path) -> bool {
        let ask = || -> Res<()> {
            let db = Self::reader(path)?;
            let slow = |_| doom("R050", "database could not be read");
            db.conn.busy_timeout(MOMENT).map_err(slow)?;
            db.begin()?;
            db.commit()
        };
        ask().is_ok()
    }

    /// Opens the database at `path` so that nothing in it can change.
    pub fn read_only(path: &Path) -> Res<Db> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags);
        let conn = conn.map_err(|_| doom("R050", "database could not be opened"))?;
        Ok(Db::plain(conn))
    }

    fn plain(conn: Connection) -> Db {
        Db {
            conn,
            fuel: Arc::default(),
            ours: Arc::default(),
            known: RefCell::default(),
            sizes: RefCell::default(),
            seen: None,
            beside: Arc::default(),
            most: Cell::new(TOO_MANY),
            patience: LONGER,
            logs: Cell::new(false),
            gathered: Cell::default(),
        }
    }

    /// The statements that made the tables, views and indexes.
    pub fn schema(&self) -> Res<Vec<String>> {
        const MADE: &str =
            "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'";
        let read = || self.conn.prepare(MADE)?.query_map([], |row| row.get(0))?.collect();
        let found: rusqlite::Result<Vec<String>> = read();
        found.map_err(|_| doom("R050", "database could not be read"))
    }

    fn transaction(&self, sql: &str) -> Res<()> {
        self.ours.store(true, Ordering::Relaxed);
        self.fuel.store(u64::MAX, Ordering::Relaxed);
        let done = self.conn.execute_batch(sql);
        self.ours.store(false, Ordering::Relaxed);
        done.map_err(|_| doom("R050", "the database could not keep the changes"))
    }

    /// Makes all changes from here on one step. Nothing is locked before the first statement. A connection
    /// that only reads sees the same state from here to the end.
    pub fn begin(&self) -> Res<()> {
        if !self.conn.is_autocommit() {
            return Ok(());
        }
        self.transaction("BEGIN")?;
        self.seen.as_ref().map_or(Ok(()), |seen| self.settle(seen))
    }

    /// Before a change of `main`: gathers it with those before and after it, until [`Db::keep`]. To write each one to the
    /// disk for good takes some milliseconds, whatever it is. Nobody can tell the difference, because they are kept
    /// before anything else happens: if the computer stops, the last ones are missing, as if it had stopped earlier.
    pub fn gather(&self, sql: &str) -> Res<()> {
        // What changes tables stands alone. And a rule that the engine looks at only in the end has to be looked at after
        // each statement, or else the program would hear of it too late.
        if !works_with_rows(sql) || self.conn.is_readonly("main").unwrap_or(true) {
            return self.keep();
        }
        if !self.conn.is_autocommit() {
            return Ok(());
        }
        self.before_a_change();
        if self.looks_later()? {
            return Ok(());
        }
        self.transaction("BEGIN IMMEDIATE")?;
        self.gathered.set(Some(Instant::now()));
        Ok(())
    }

    /// Whether a table has references that are looked at only at the end of a transaction.
    fn looks_later(&self) -> Res<bool> {
        const LATER: &str = "SELECT count(*) FROM sqlite_schema WHERE sql LIKE '%deferr%'";
        self.fuel.store(u64::MAX, Ordering::Relaxed);
        let found =
            self.conn.prepare_cached(LATER).and_then(|mut s| s.query_row([], |row| row.get::<_, i64>(0)));
        found.map(|n| n > 0).map_err(|_| REJECTED)
    }

    /// Whether others have waited long enough.
    pub fn gathered_enough(&self) -> bool {
        self.gathered.get().is_some_and(|since| since.elapsed() > GATHERS)
    }

    /// Keeps for good what was gathered.
    pub fn keep(&self) -> Res<()> {
        let long = self.gathered_enough();
        if self.gathered.take().is_none() {
            return Ok(());
        }
        if let Err(why) = self.commit() {
            self.undo()?;
            return Err(why);
        }
        if long {
            std::thread::sleep(GAP);
        }
        Ok(())
    }

    /// Fixes the state that is seen, and makes sure that the tables are known as they are in it. The engine
    /// looks for a change of the tables only when a statement runs, and by then their names were checked.
    fn settle(&self, seen: &Cell<i64>) -> Res<()> {
        self.ours.store(true, Ordering::Relaxed);
        self.fuel.store(u64::MAX, Ordering::Relaxed);
        let look = || -> rusqlite::Result<i64> {
            // This one reads the tables again if they are not the ones that the engine remembers.
            self.conn
                .prepare_cached("SELECT count(*) FROM sqlite_schema WHERE 0")?
                .query_row([], |_| Ok(()))?;
            self.conn.prepare_cached("PRAGMA schema_version")?.query_row([], |row| row.get(0))
        };
        let version = look();
        self.ours.store(false, Ordering::Relaxed);
        let version = version.map_err(|_| doom("R050", "database could not be read"))?;
        if seen.replace(version) != version {
            self.forget();
        }
        Ok(())
    }

    /// Keeps the changes since [`Db::begin`].
    pub fn commit(&self) -> Res<()> {
        if self.conn.is_autocommit() {
            Ok(())
        } else {
            self.transaction("COMMIT")?;
            self.tidy();
            Ok(())
        }
    }

    /// Begins with the changes beside the database again from the start, if there are too many of them.
    fn tidy(&self) {
        let pages = self.beside.load(Ordering::Relaxed);
        if pages < self.most.get() {
            return;
        }
        let begin_again = || -> rusqlite::Result<bool> {
            self.conn.busy_timeout(MOMENT)?;
            self.ours.store(true, Ordering::Relaxed);
            let waited = self.conn.query_row("PRAGMA wal_checkpoint(RESTART)", [], |row| row.get(0));
            self.ours.store(false, Ordering::Relaxed);
            self.conn.busy_timeout(self.patience)?;
            waited
        };
        if begin_again().unwrap_or(true) {
            // Somebody still reads. The next try is not for every change.
            self.most.set(pages.saturating_add(TOO_MANY));
        } else {
            self.most.set(TOO_MANY);
            self.beside.store(0, Ordering::Relaxed);
        }
    }

    /// Undoes the changes since [`Db::begin`]. Returns whether there were any to undo. Some errors
    /// make the engine do this by itself.
    pub fn undo(&self) -> Res<bool> {
        // The tables may be again what they were.
        self.forget();
        if self.conn.is_autocommit() {
            return Ok(false);
        }
        self.transaction("ROLLBACK").map(|()| true)
    }

    /// Runs `f` with the program's remaining fuel, which long statements consume.
    fn metered<T>(&self, fuel: &mut u64, f: impl FnOnce() -> Res<T>) -> Res<T> {
        self.fuel.store(*fuel, Ordering::Relaxed);
        let result = f();
        *fuel = self.fuel.load(Ordering::Relaxed);
        match result {
            Err(_) if *fuel == 0 => Err(FUEL),
            r => r,
        }
    }

    /// Forgets every statement that was kept ready.
    fn forget(&self) {
        self.known.borrow_mut().clear();
        self.sizes.replace(None);
        self.conn.flush_prepared_statement_cache();
    }

    /// Keeps what was found out about `sql`, if it is short.
    fn remember(&self, sql: &str, known: Known) {
        let mut all = self.known.borrow_mut();
        if all.len() >= MOST_KNOWN {
            all.clear();
        }
        if works_with_rows(sql) && sql.len() <= LONGEST_KNOWN {
            all.insert(sql.into(), known);
        }
    }

    /// Runs a statement that is known, with `run`. `None` if it is not. A result that `depends` on what was
    /// known about the tables does not count if somebody else changed them, and is `None` too.
    fn again<T>(
        &self,
        sql: &str,
        params: &[&Value],
        depends: bool,
        run: impl FnOnce(&mut Statement, Known) -> Res<T>,
    ) -> Option<Res<T>> {
        let known = self.known.borrow().get(sql)?.clone();
        // The price is known, so what the engine asks for meanwhile does not count.
        let fuel = self.fuel.swap(u64::MAX, Ordering::Relaxed);
        let ready = self.conn.prepare_cached(sql);
        self.fuel.store(fuel, Ordering::Relaxed);
        let mut stmt = ready.ok()?;
        let Some(left) = fuel.checked_sub(known.price) else {
            self.fuel.store(0, Ordering::Relaxed);
            return Some(Err(FUEL));
        };
        self.fuel.store(left, Ordering::Relaxed);
        // The engine asks for fuel every so many steps of this statement, counted from here.
        stmt.reset_status(StatementStatus::VmStep);
        stmt.reset_status(StatementStatus::RePrepare);
        let result = self.bind(&mut stmt, sql, params).and_then(|()| run(&mut stmt, known));
        if stmt.get_status(StatementStatus::RePrepare) == 0 {
            return Some(result);
        }
        drop(stmt);
        self.forget();
        if !depends {
            return Some(result);
        }
        self.fuel.store(fuel, Ordering::Relaxed);
        None
    }

    /// Prepares the only statement in `sql` and binds every parameter. Also says what it cost.
    fn prepare<'c>(&'c self, sql: &str, params: &[&Value]) -> Res<(Statement<'c>, u64)> {
        // The engine stops reading at a NUL, which would hide the text after it.
        if sql.contains('\0') {
            return Err(REJECTED);
        }
        let (words, too_many) = self.words(sql)?;
        let layout = self.pay_for(sql, words)?;
        if too_many {
            return Err(TOO_MANY_NAMES);
        }
        let before = self.fuel.load(Ordering::Relaxed);
        let mut batch = Batch::new(&self.conn, sql);
        let mut stmt = batch.next().map_err(|_| REJECTED)?.ok_or(REJECTED)?;
        if !matches!(batch.next(), Ok(None)) {
            return Err(doom("R050", "a template must hold exactly one SQL statement"));
        }
        let price = layout + before.saturating_sub(self.fuel.load(Ordering::Relaxed));
        self.bind(&mut stmt, sql, params)?;
        Ok((stmt, price))
    }

    fn bind(&self, stmt: &mut Statement, sql: &str, params: &[&Value]) -> Res<()> {
        if stmt.parameter_count() != params.len() {
            return Err(doom("R050", "SQL parameters do not match the statement"));
        }
        for (i, p) in params.iter().enumerate() {
            let v = match &p.data {
                Data::Str(t) | Data::Html(t) | Data::Json(t) => ValueRef::Text(t.as_str().as_bytes()),
                Data::Int(n) => ValueRef::Integer(*n),
                Data::Bool(b) => ValueRef::Integer((*b).into()),
                Data::None | Data::List(_) | Data::Map(_) | Data::File(_) | Data::Upload(_) => {
                    return Err(doom("R004", "SQL parameters must be strings, integers or booleans"))
                }
            };
            stmt.raw_bind_parameter(i + 1, v).map_err(|_| REJECTED)?;
        }
        self.guessed(sql, params)
    }

    /// Refuses a statement in which a visitor asks for a record by its number.
    fn guessed(&self, sql: &str, params: &[&Value]) -> Res<()> {
        let number = |p: &Value| match &p.data {
            Data::Int(_) => true,
            _ => p.as_text().is_some_and(|t| id::counts(t.as_str())),
        };
        let mut asked = params.iter().enumerate().filter(|(_, p)| p.deep().visitor() && number(p)).peekable();
        if asked.peek().is_none() {
            return Ok(());
        }
        let compared = compared(sql);
        for (i, _) in asked {
            for column in compared.iter().filter(|c| c.value == i).flat_map(|c| &c.columns) {
                if names_record(column) || self.numbered(None, column)? {
                    return Err(NUMBERED);
                }
            }
        }
        Ok(())
    }

    /// Whether the column alone is the key of its table and holds whole numbers. Without a table, any
    /// table with such a column counts. The list of tables that the engine offers reads every view too, so this
    /// one is another.
    fn numbered(&self, table: Option<&str>, column: &str) -> Res<bool> {
        const KEYS: &str =
            "SELECT count(*) FROM (SELECT name, 'main' AS schema FROM sqlite_schema WHERE type = 'table' UNION ALL \
                                   SELECT name, 'temp' FROM sqlite_temp_schema WHERE type = 'table') AS t, \
                            pragma_table_info(t.name, t.schema) AS c \
                            WHERE t.name = ifnull(?1, t.name) AND c.name = ?2 COLLATE NOCASE AND c.pk > 0 \
                            AND upper(c.type) LIKE '%INT%' \
                            AND (SELECT count(*) FROM pragma_table_info(t.name, t.schema) WHERE pk > 0) = 1";
        self.ours.store(true, Ordering::Relaxed);
        let left = self.fuel.swap(u64::MAX, Ordering::Relaxed);
        let found = self
            .conn
            .prepare_cached(KEYS)
            .and_then(|mut s| s.query_row((table, column), |row| row.get::<_, i64>(0)));
        self.fuel.store(left, Ordering::Relaxed);
        self.ours.store(false, Ordering::Relaxed);
        found.map(|n| n > 0).map_err(|_| REJECTED)
    }

    /// The tables of the database whose only key is a whole number.
    pub fn numbered_tables(&self) -> Res<Vec<String>> {
        const TABLES: &str =
            "SELECT t.name FROM pragma_table_list AS t, pragma_table_info(t.name, t.schema) AS c \
                              WHERE t.type = 'table' AND t.name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
                              GROUP BY t.schema, t.name \
                              HAVING sum(c.pk > 0) = 1 AND sum(c.pk > 0 AND upper(c.type) LIKE '%INT%') = 1 \
                              ORDER BY t.name";
        self.ours.store(true, Ordering::Relaxed);
        let left = self.fuel.swap(u64::MAX, Ordering::Relaxed);
        let read = || self.conn.prepare(TABLES)?.query_map([], |row| row.get(0))?.collect();
        let found: rusqlite::Result<Vec<String>> = read();
        self.fuel.store(left, Ordering::Relaxed);
        self.ours.store(false, Ordering::Relaxed);
        found.map_err(|_| REJECTED)
    }

    /// Which columns of a result hold numbers of records: the names in the statement say so, or the
    /// table that a column comes from. `whole` says which columns could hold whole numbers, because asking
    /// the database is only worth it for those. Also says whether the answer depends on nothing but the
    /// tables of the statement.
    fn records(&self, sql: &str, stmt: &Statement, whole: &[bool]) -> Res<(Vec<Record>, bool)> {
        let shows = shown(sql);
        let mut own = true;
        let mut column = |i: usize| -> Res<Record> {
            let shown = shows.get(i);
            if let Some(Shown::Computed(words)) = shown {
                for word in words {
                    if names_record(word) {
                        return Ok(Record::Within);
                    }
                    own = false;
                    if self.numbered(None, word)? {
                        return Ok(Record::Within);
                    }
                }
            } else if shown.is_some_and(Shown::record) {
                return Ok(Record::Yes);
            }
            let Some((_, table, name, ..)) = stmt.column_metadata(i).map_err(|_| REJECTED)? else {
                return Ok(Record::No);
            };
            let (Ok(table), Ok(name)) = (table.to_str(), name.to_str()) else { return Err(REJECTED) };
            let whole = whole.get(i).copied().unwrap_or(true);
            let record = names_record(name) || (whole && self.numbered(Some(table), name)?);
            Ok(if record { Record::Yes } else { Record::No })
        };
        let records = (0..stmt.column_count()).map(&mut column).collect::<Res<Vec<_>>>()?;
        Ok((records, own))
    }

    /// The rows of a statement that only reads. With `row`, every column is checked against it.
    pub fn query(
        &self,
        heap: &Heap,
        fuel: &mut u64,
        sql: &str,
        params: &[&Value],
        row: Option<&[Column]>,
    ) -> Res<Value> {
        let fits = |stmt: &Statement| -> Res<Vec<bool>> {
            if !stmt.readonly() {
                return Err(doom("R050", "db.query only reads; use db.exec to change data"));
            }
            let columns = stmt.column_count();
            if row.is_some_and(|row| row.len() != columns) {
                return Err(doom("R004", "the query does not have one column for each field"));
            }
            let whole = |i: usize| row.and_then(|row| row.get(i)).is_none_or(|c| matches!(c.kind, Kind::Int));
            Ok((0..columns).map(whole).collect::<Vec<bool>>())
        };
        self.metered(fuel, || {
            let before = self.again(sql, params, true, |stmt: &mut Statement, known| {
                let whole = fits(stmt)?;
                match known.columns {
                    Some((asked, records)) if asked == whole => rows(heap, stmt, row, &records),
                    _ => {
                        let (records, _) = self.records(sql, stmt, &whole)?;
                        rows(heap, stmt, row, &records)
                    }
                }
            });
            if let Some(result) = before {
                return result;
            }
            let (mut stmt, price) = self.prepare(sql, params)?;
            let whole = fits(&stmt)?;
            let (records, own) = self.records(sql, &stmt, &whole)?;
            let result = rows(heap, &mut stmt, row, &records)?;
            self.remember(sql, Known { price, columns: own.then_some((whole, records)) });
            Ok(result)
        })
    }

    /// Runs a statement to its end and returns how many rows it changed.
    pub fn exec(&self, fuel: &mut u64, sql: &str, params: &[&Value]) -> Res<i64> {
        let run = |stmt: &mut Statement| {
            let before = self.conn.total_changes();
            let mut rows = stmt.raw_query();
            while rows.next().map_err(|_| REJECTED)?.is_some() {}
            // `changes` still holds the previous count after a statement that changes no rows.
            let changed = if self.conn.total_changes() == before { 0 } else { self.conn.changes() };
            i64::try_from(changed).map_err(|_| REJECTED)
        };
        // A statement that is known does not make a table.
        if !self.known.borrow().contains_key(sql) && numbers_records(sql).is_some() {
            return Err(NUMBERED);
        }
        // The engine does not ask before it gives a table a new name.
        if !works_with_rows(sql) && reserved(sql) {
            return Err(REJECTED);
        }
        self.before_a_change();
        self.metered(fuel, || {
            if let Some(result) = self.again(sql, params, false, |stmt, _| run(stmt)) {
                return result;
            }
            let (mut stmt, price) = self.prepare(sql, params)?;
            let changed = run(&mut stmt);
            drop(stmt);
            if works_with_rows(sql) {
                self.remember(sql, Known { price, columns: None });
            } else {
                self.forget();
            }
            changed
        })
    }
}

/// Whether a statement only reads or changes rows. Any other could change the tables, and then nothing that
/// was known about them holds.
fn works_with_rows(sql: &str) -> bool {
    let first = sql.trim_start().split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or_default();
    // Behind WITH stands one of the others.
    ["select", "insert", "update", "delete", "with"].iter().any(|w| first.eq_ignore_ascii_case(w))
}

/// Runs a query to its end and reads its rows.
fn rows(heap: &Heap, stmt: &mut Statement, row: Option<&[Column]>, records: &[Record]) -> Res<Value> {
    let mut rows = stmt.raw_query();
    let mut out = Vec::new();
    while out.len() < limits::LIST {
        let Some(found) = rows.next().map_err(|_| REJECTED)? else { break };
        let mut cells = Vec::with_capacity(records.len());
        for (i, record) in records.iter().enumerate() {
            let cell = found.get_ref(i).map_err(|_| REJECTED)?;
            cells.push(match row.and_then(|row| row.get(i)) {
                Some(column) => column.read(heap, cell, *record)?,
                None => untyped(heap, cell, *record)?,
            });
        }
        out.push(heap.list(cells, Label::U)?);
    }
    heap.list(out, Label::U)
}

#[cfg(test)]
#[path = "db_tests.rs"]
mod tests;
