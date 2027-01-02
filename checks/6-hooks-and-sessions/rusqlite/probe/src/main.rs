// One case of the hooks, the tracing or the sessions, over the original
// (rusqlite) or ox-rusqlite: hooks-probe CASE DIRECTORY. A time_ case prints
// milliseconds, any other what the program was told.
use rusqlite::hooks::{Action, AuthAction, AuthContext, Authorization, PreUpdateCase};
use rusqlite::session::{Changegroup, ConflictAction, ConflictType, Session};
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Error, Result};
use std::fmt::Write;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Log = Arc<Mutex<String>>;

fn say(log: &Log, text: &str) {
    write!(log.lock().unwrap(), "{text}; ").unwrap();
}

fn said(log: &Log) -> String {
    log.lock().unwrap().trim_end_matches([';', ' ']).to_string()
}

fn code(e: &Error) -> String {
    match e.sqlite_error() {
        Some(e) => format!("error {}", e.extended_code),
        None => "error of rusqlite".into(),
    }
}

fn outcome<T>(r: Result<T>) -> String {
    r.map_or_else(|e| code(&e), |_| "ok".into())
}

fn value(v: Result<ValueRef<'_>>) -> String {
    match v {
        Ok(ValueRef::Null) => "NULL".into(),
        Ok(ValueRef::Integer(i)) => i.to_string(),
        Ok(ValueRef::Real(r)) => format!("{r:?}"),
        Ok(ValueRef::Text(t)) => format!("'{}'", String::from_utf8_lossy(t)),
        Ok(ValueRef::Blob(b)) => format!("x{b:02x?}"),
        Err(e) => code(&e),
    }
}

/// What a changeset of a session without changes, read inside a BEGIN, leaves
/// of the file's locks: whether another connection can write, and then this one.
fn session_without_changes(dir: &str, journal: &str) -> Result<String> {
    let open = || -> Result<Connection> {
        let c = Connection::open(format!("{dir}/a.db"))?;
        c.busy_timeout(std::time::Duration::ZERO)?;
        Ok(c)
    };
    let (c, other) = (open()?, open()?);
    c.execute_batch(&format!("PRAGMA journal_mode={journal}; CREATE TABLE t(id INTEGER PRIMARY KEY, a); INSERT INTO t VALUES(1,1); BEGIN"))?;
    let mut session = Session::new(&c)?;
    session.attach(None::<&str>)?;
    let mut set = vec![];
    session.changeset_strm(&mut set)?;
    Ok(format!(
        "changeset of {} bytes, state {:?}, other writes: {}, this writes: {}, commit: {}",
        set.len(),
        c.transaction_state(None::<&str>)?,
        outcome(other.execute("INSERT INTO t VALUES(2,2)", [])),
        outcome(c.execute("INSERT INTO t VALUES(3,3)", [])),
        outcome(c.execute_batch("COMMIT")),
    ))
}

/// What a changeset of a session whose table was dropped, asked for a second
/// time and inside a BEGIN, leaves locked: whether another connection can commit.
fn session_of_a_dropped_table(dir: &str) -> Result<String> {
    let open = || -> Result<Connection> {
        let c = Connection::open(format!("{dir}/a.db"))?;
        c.busy_timeout(std::time::Duration::ZERO)?;
        Ok(c)
    };
    let (c, other) = (open()?, open()?);
    c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY); CREATE TABLE gone(x PRIMARY KEY)")?;
    let mut session = Session::new(&c)?;
    session.attach(None::<&str>)?;
    c.execute_batch("INSERT INTO gone VALUES(1); DROP TABLE gone")?;
    let first = outcome(session.changeset().map(|_| 0));
    c.execute_batch("BEGIN")?;
    let second = outcome(session.changeset().map(|_| 0));
    Ok(format!("changeset: {first}, in BEGIN: {second}, state {:?}, other writes: {}", c.transaction_state(None::<&str>)?, outcome(other.execute("INSERT INTO t VALUES(2)", []))))
}

/// What a pre-update hook is told of a change.
fn change(case: &PreUpdateCase) -> String {
    let mut s = String::new();
    if let PreUpdateCase::Delete(o) | PreUpdateCase::Update { old_value_accessor: o, .. } = case {
        write!(s, " old {} depth {}:", o.get_old_row_id(), o.get_query_depth()).unwrap();
        (0..o.get_column_count()).for_each(|i| write!(s, " {}", value(o.get_old_column_value(i))).unwrap());
    }
    if let PreUpdateCase::Insert(n) | PreUpdateCase::Update { new_value_accessor: n, .. } = case {
        write!(s, " new {} depth {}:", n.get_new_row_id(), n.get_query_depth()).unwrap();
        (0..n.get_column_count()).for_each(|i| write!(s, " {}", value(n.get_new_column_value(i))).unwrap());
    }
    s
}

const SCHEMA: &str = "CREATE TABLE t(id INTEGER PRIMARY KEY, name TEXT, x, y REAL);
    CREATE TABLE w(k TEXT, l INT, v, PRIMARY KEY(k, l)) WITHOUT ROWID;
    INSERT INTO t VALUES(1,'one',NULL,1.5),(2,'two',x'00ff',2),(3,'three',7,-0.25);
    INSERT INTO w VALUES('a',1,'first'),('b',2,NULL);";
const CHANGES: &str = "INSERT INTO t VALUES(10,'ten',x'',1e300); UPDATE t SET x='new', id=20 WHERE id=2; UPDATE t SET y=y;
    DELETE FROM t WHERE id=3; INSERT OR REPLACE INTO t VALUES(1,'again',1,1); INSERT INTO w VALUES('c',3,x'01');
    UPDATE w SET v='second' WHERE k='a'; DELETE FROM w WHERE k='b'; ALTER TABLE t ADD COLUMN z DEFAULT 'later';
    UPDATE t SET name='z' WHERE id=20; DELETE FROM t WHERE id=20;";

fn memory(sql: &str) -> Result<Connection> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(sql)?;
    Ok(c)
}

fn preupdate(sql: &str, changes: &str) -> Result<String> {
    let (log, mut c) = (Log::default(), memory(sql)?);
    let l = log.clone();
    c.preupdate_hook(Some(move |a: Action, db: &str, table: &str, case: &PreUpdateCase| {
        say(&l, &format!("{a:?} {db}.{table}{}", change(case)))
    }))?;
    let end = outcome(c.execute_batch(changes));
    say(&log, &end);
    Ok(said(&log))
}

fn hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}

/// All rows of the tables, in order.
fn rows(c: &Connection, tables: &[&str]) -> Result<String> {
    let mut s = String::new();
    for t in tables {
        let mut q = c.prepare(&format!("SELECT * FROM {t} ORDER BY 1, 2"))?;
        let n = q.column_count();
        let mut r = q.query([])?;
        write!(s, "{t}").unwrap();
        while let Some(r) = r.next()? {
            let v: Vec<String> = (0..n).map(|i| value(r.get_ref(i))).collect();
            write!(s, " ({})", v.join(",")).unwrap();
        }
        s.push(' ');
    }
    Ok(s)
}

fn recorded(c: &Connection, tables: Option<&str>, changes: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut s = Session::new(c)?;
    s.attach(tables)?;
    c.execute_batch(changes)?;
    let (mut set, mut patch) = (vec![], vec![]);
    s.changeset_strm(&mut set)?;
    s.patchset_strm(&mut patch)?;
    Ok((set, patch))
}

fn apply(c: &Connection, set: &[u8], answer: impl Fn(&ConflictType) -> ConflictAction + Send + 'static) -> Result<String> {
    let log = Log::default();
    let l = log.clone();
    let r = c.apply_strm(&mut &set[..], None::<fn(&str) -> bool>, move |t, _| {
        say(&l, &format!("{t:?}"));
        answer(&t)
    });
    say(&log, &outcome(r));
    Ok(format!("{} {}", said(&log), rows(c, &["t", "w"])?))
}

/// A small generator of random numbers (xorshift).
struct Random(u64);
impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn value(&mut self) -> String {
        match self.below(6) {
            0 => "NULL".into(),
            1 => format!("{}", self.below(9)),
            2 => format!("{}.5", self.below(9)),
            3 => format!("x'{:04x}'", self.below(60000)),
            4 => "''".into(),
            _ => format!("'text {}'", self.below(9)),
        }
    }
    fn change(&mut self) -> String {
        let (id, k, l) = (self.below(12), self.below(3), self.below(3));
        let (a, b) = (self.value(), self.value());
        match self.below(6) {
            0 | 1 => format!("INSERT OR REPLACE INTO t VALUES({id},{a},{b},1);"),
            2 => format!("UPDATE t SET x={a}, name={b} WHERE id>={id};"),
            3 => format!("DELETE FROM t WHERE id={id};"),
            4 => format!("INSERT OR IGNORE INTO w VALUES('k{k}',{l},{a});"),
            _ => format!("UPDATE w SET v={a} WHERE l={l};"),
        }
    }
}

fn session_random() -> Result<String> {
    let (mut r, mut all) = (Random(0x9e3779b97f4a7c15), String::new());
    for _ in 0..300 {
        let (a, b) = (memory(SCHEMA)?, memory(SCHEMA)?);
        for _ in 0..3 {
            let changes: String = (0..1 + r.below(8)).map(|_| r.change()).collect();
            let (set, patch) = recorded(&a, None, &changes)?;
            write!(all, "{:x} {:x} ", hash(&set), hash(&patch)).unwrap();
            if r.below(2) == 0 {
                b.execute_batch(&r.change())?;
            }
            let one = r.below(2) == 0;
            all += &apply(&b, if one { &set } else { &patch }, |t| match t {
                ConflictType::SQLITE_CHANGESET_DATA | ConflictType::SQLITE_CHANGESET_CONFLICT => ConflictAction::SQLITE_CHANGESET_REPLACE,
                _ => ConflictAction::SQLITE_CHANGESET_OMIT,
            })?;
        }
    }
    Ok(format!("300 programs: {} bytes, {:x}", all.len(), hash(all.as_bytes())))
}

static SEEN: AtomicUsize = AtomicUsize::new(0);
fn seen(n: usize) {
    SEEN.fetch_add(n, Relaxed);
}

fn filled(rows: usize, text: usize) -> Result<Connection> {
    memory(&format!(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, n INT, name TEXT, x REAL); CREATE TABLE u(x);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{rows})
         INSERT INTO t SELECT i, i, printf('%.*c', {text}, 'n'), i*0.5 FROM n"
    ))
}

fn read_all(case: &PreUpdateCase) {
    let len = |v: Result<ValueRef<'_>>| match v {
        Ok(ValueRef::Text(t)) => t.len(),
        _ => 1,
    };
    if let PreUpdateCase::Delete(o) | PreUpdateCase::Update { old_value_accessor: o, .. } = case {
        seen((0..o.get_column_count()).map(|i| len(o.get_old_column_value(i))).sum());
    }
    if let PreUpdateCase::Insert(n) | PreUpdateCase::Update { new_value_accessor: n, .. } = case {
        seen((0..n.get_column_count()).map(|i| len(n.get_new_column_value(i))).sum());
    }
}

const UPDATE: &str = "UPDATE t SET n=n+1";
const INSERT: &str = "INSERT INTO t SELECT id+10000000, n, name, x FROM t";
const DELETE: &str = "DELETE FROM t WHERE id>0";

fn time(case: &str) -> Result<()> {
    let million = 1_000_000;
    let mut c = match case {
        "time_commit_hook" | "time_authorizer" => filled(1, 9)?,
        "time_preupdate_update_large_unread" => filled(900, 1_000_000)?,
        "time_progress_every_1000" => filled(6 * million, 9)?,
        _ => filled(million, 9)?,
    };
    let sql = match case {
        c if c.contains("insert") => INSERT,
        c if c.contains("delete") => DELETE,
        _ => UPDATE,
    };
    if case.ends_with("all_values") {
        c.preupdate_hook(Some(|_: Action, _: &str, _: &str, x: &PreUpdateCase| read_all(x)))?;
    } else if case.starts_with("time_preupdate") {
        c.preupdate_hook(Some(|_: Action, _: &str, _: &str, _: &PreUpdateCase| seen(1)))?;
    }
    match case {
        "time_update_hook" => c.update_hook(Some(|_: Action, _: &str, _: &str, _: i64| seen(1)))?,
        "time_commit_hook" => c.commit_hook(Some(|| {
            seen(1);
            false
        }))?,
        "time_progress_every_1000" => c.progress_handler(1000, Some(|| {
            seen(1);
            false
        }))?,
        "time_authorizer" => c.authorizer(Some(|_: AuthContext<'_>| {
            seen(1);
            Authorization::Allow
        }))?,
        _ => (),
    }
    let start = Instant::now();
    match case {
        "time_commit_hook" => {
            let mut s = c.prepare("INSERT INTO u VALUES(?1)")?;
            for i in 0..200_000 {
                s.execute([i])?;
            }
        }
        "time_authorizer" => {
            for _ in 0..30_000 {
                c.prepare("SELECT id, n, name, x FROM t WHERE id=?1 AND n>5")?;
            }
        }
        "time_progress_every_1000" => {
            c.query_row("SELECT sum(n) FROM t", [], |r| r.get::<_, i64>(0))?;
        }
        _ => c.execute_batch(sql)?,
    }
    println!("{}", start.elapsed().as_millis());
    assert!(SEEN.load(Relaxed) > 0, "the hook was not called");
    Ok(())
}

/// Milliseconds of calls of one blob that stays open: 1,000 rows of 100 bytes
/// and one of 1 MB.
fn time_blob(case: &str) -> Result<()> {
    let c = Connection::open_in_memory()?;
    c.execute_batch(
        "CREATE TABLE b(id INTEGER PRIMARY KEY, x BLOB);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1000) INSERT INTO b SELECT i, zeroblob(100) FROM n;
         INSERT INTO b VALUES(2000, zeroblob(1000000))",
    )?;
    let row = if case.ends_with("4096") { 2000 } else { 1 };
    let mut blob = c.blob_open("main", "b", "x", row, case.ends_with("read_only"))?;
    let mut buf = [0u8; 4096];
    let start = Instant::now();
    match case {
        "time_blob_read_8" => {
            for i in 0..12_000_000 {
                blob.read_at(&mut buf[..8], i % 90)?;
            }
        }
        "time_blob_write_8" => {
            for i in 0..12_000_000 {
                blob.write_at(&buf[..8], i % 90)?;
            }
        }
        "time_blob_read_4096" => {
            for i in 0..2_000_000 {
                blob.read_at(&mut buf, i % 200 * 4096)?;
            }
        }
        _ => {
            for i in 0..5_000_000 {
                blob.reopen(1 + i % 1000)?;
            }
        }
    }
    println!("{}", start.elapsed().as_millis());
    Ok(())
}

fn hooks_in_order() -> Result<String> {
    let (log, mut c) = (Log::default(), memory(SCHEMA)?);
    let l = log.clone();
    c.update_hook(Some(move |a: Action, db: &str, t: &str, id: i64| say(&l, &format!("{a:?} {db}.{t} {id}"))))?;
    let l = log.clone();
    c.commit_hook(Some(move || {
        let refuse = l.lock().unwrap().contains(" 99");
        say(&l, if refuse { "commit refused" } else { "commit" });
        refuse
    }))?;
    let l = log.clone();
    c.rollback_hook(Some(move || say(&l, "rollback")))?;
    for sql in [
        "INSERT INTO t(id) VALUES(5)",
        "BEGIN; UPDATE t SET x=1 WHERE id<3; COMMIT",
        "BEGIN; DELETE FROM t; ROLLBACK",
        "INSERT INTO t(id) VALUES(5)",
        "SELECT 1",
        "INSERT INTO t(id) VALUES(99)",
    ] {
        let end = outcome(c.execute_batch(sql));
        say(&log, &end);
    }
    Ok(said(&log) + " " + &rows(&c, &["t"])?)
}

fn run(case: &str, dir: &str) -> Result<String> {
    Ok(match case {
        "control_version" => rusqlite::version().to_string(),
        "preupdate_values" => preupdate(SCHEMA, CHANGES)?,
        "preupdate_in_triggers" => preupdate(
            "CREATE TABLE t(a, b); CREATE TABLE log(id INTEGER PRIMARY KEY, a); CREATE TABLE last(a);
             CREATE TRIGGER one AFTER INSERT ON t BEGIN INSERT INTO log(a) VALUES(new.a); END;
             CREATE TRIGGER two AFTER INSERT ON log BEGIN INSERT INTO last VALUES(new.a); DELETE FROM last WHERE a='x'; END;",
            "INSERT INTO t VALUES('x',1),(2,NULL); UPDATE t SET b=3; DELETE FROM log",
        )?,
        "hooks_in_order" => hooks_in_order()?,
        "hook_removed" => {
            let (log, mut c) = (Log::default(), memory(SCHEMA)?);
            let l = log.clone();
            c.preupdate_hook(Some(move |a: Action, _: &str, _: &str, _: &PreUpdateCase| say(&l, &format!("first {a:?}"))))?;
            c.execute_batch("DELETE FROM t WHERE id=1")?;
            let l = log.clone();
            c.preupdate_hook(Some(move |a: Action, _: &str, _: &str, _: &PreUpdateCase| say(&l, &format!("second {a:?}"))))?;
            c.execute_batch("DELETE FROM t WHERE id=2")?;
            c.preupdate_hook(None::<fn(Action, &str, &str, &PreUpdateCase)>)?;
            c.execute_batch("DELETE FROM t WHERE id=3")?;
            format!("{}; {} holders", said(&log), Arc::strong_count(&log))
        }
        "progress_stops" => {
            let mut c = filled(1000, 9)?;
            let calls = Arc::new(AtomicUsize::new(0));
            let n = calls.clone();
            c.progress_handler(100, Some(move || n.fetch_add(1, Relaxed) == 4))?;
            let end = outcome(c.query_row("SELECT count(*) FROM t a, t b", [], |r| r.get::<_, i64>(0)));
            format!("{end} after {} calls", calls.load(Relaxed))
        }
        "authorizer_denies" => {
            let (log, mut c) = (Log::default(), memory(SCHEMA)?);
            let l = log.clone();
            c.authorizer(Some(move |x: AuthContext<'_>| {
                say(&l, &format!("{:?} {:?} {:?}", x.action, x.database_name, x.accessor));
                match x.action {
                    AuthAction::Read { column_name: "x", .. } => Authorization::Ignore,
                    AuthAction::Delete { .. } => Authorization::Deny,
                    _ => Authorization::Allow,
                }
            }))?;
            for sql in ["SELECT name, x FROM t WHERE id=3", "DELETE FROM t", "CREATE VIEW v AS SELECT id FROM t", "SELECT * FROM v"] {
                let end = c.prepare(sql).and_then(|mut s| s.query([])?.next().map(|r| r.map(|r| value(r.get_ref(0)))));
                say(&log, &end.map_or_else(|e| code(&e), |v| format!("{v:?}")));
            }
            said(&log)
        }
        "trace_events" => {
            let (log, mut c) = (Log::default(), memory(SCHEMA)?);
            static TOLD: Mutex<String> = Mutex::new(String::new());
            c.trace_v2(TraceEventCodes::all(), Some(|e: TraceEvent<'_>| {
                let text = match e {
                    TraceEvent::Stmt(s, sql) => format!("stmt {sql} = {:?}", s.expanded_sql()),
                    TraceEvent::Profile(s, _) => format!("profile {}", s.sql()),
                    TraceEvent::Row(s) => format!("row {}", s.sql()),
                    TraceEvent::Close(d) => format!("close {} {:?}", d.is_autocommit(), d.db_filename()),
                    _ => "other".into(),
                };
                *TOLD.lock().unwrap() += &(text + "; ");
            }))?;
            c.query_row("SELECT name FROM t WHERE id=?1", [2], |_| Ok(()))?;
            c.execute("UPDATE w SET v=?1", ["it's"])?;
            say(&log, &outcome(c.execute_batch("SELECT 1; SELECT * FROM nothing")));
            let end = c.close().map_err(|(_, e)| e);
            say(&log, &outcome(end));
            let told = TOLD.lock().unwrap().clone();
            told + &said(&log)
        }
        "session_records" => {
            let changes = "INSERT INTO t VALUES(10,'ten',x'',1e300); UPDATE t SET x='new' WHERE id=2; DELETE FROM t WHERE id=3; UPDATE w SET v=NULL";
            let (set, patch) = recorded(&memory(SCHEMA)?, None, changes)?;
            let (one, _) = recorded(&memory(SCHEMA)?, Some("w"), changes)?;
            let mut g = Changegroup::new()?;
            g.add_stream(&mut &set[..])?;
            g.add_stream(&mut &one[..])?;
            let mut both = vec![];
            g.output_strm(&mut both)?;
            format!("set {set:02x?} patch {patch:02x?} one {one:02x?} both {:x}", hash(&both))
        }
        "session_applies" => {
            let (a, b, d) = (memory(SCHEMA)?, memory(SCHEMA)?, memory(SCHEMA)?);
            let (set, patch) = recorded(&a, None, "INSERT INTO t VALUES(4,'x',1,1); DELETE FROM t WHERE id=1; UPDATE w SET v='new'")?;
            let stop = |_: &ConflictType| ConflictAction::SQLITE_CHANGESET_ABORT;
            format!("{}| {}| {}", rows(&a, &["t", "w"])?, apply(&b, &set, stop)?, apply(&d, &patch, stop)?)
        }
        "session_conflicts" => {
            let mut out = String::new();
            for answer in 0..3 {
                let (a, b) = (memory(SCHEMA)?, memory(SCHEMA)?);
                let (set, _) = recorded(&a, None, "INSERT INTO t VALUES(4,'x',1,1); DELETE FROM t WHERE id=1; UPDATE w SET v='new'")?;
                b.execute_batch("INSERT INTO t VALUES(4,'mine',0,0); UPDATE t SET name='mine' WHERE id=1; DELETE FROM w WHERE k='a'")?;
                out += &apply(&b, &set, move |t| match (answer, t) {
                    (0, _) => ConflictAction::SQLITE_CHANGESET_OMIT,
                    (1, ConflictType::SQLITE_CHANGESET_DATA | ConflictType::SQLITE_CHANGESET_CONFLICT) => ConflictAction::SQLITE_CHANGESET_REPLACE,
                    (1, _) => ConflictAction::SQLITE_CHANGESET_OMIT,
                    _ => ConflictAction::SQLITE_CHANGESET_ABORT,
                })?;
                out += "| ";
            }
            out
        }
        "session_without_changes_wal" => session_without_changes(dir, "WAL")?,
        "session_without_changes_journal" => session_without_changes(dir, "DELETE")?,
        "session_of_a_dropped_table" => session_of_a_dropped_table(dir)?,
        "session_random" => session_random()?,
        _ => panic!("no such case"),
    })
}

fn main() {
    let case = std::env::args().nth(1).expect("a case");
    if case.starts_with("time_blob") {
        time_blob(&case).expect("setup");
        return;
    }
    if case.starts_with("time_") {
        time(&case).expect("setup");
        return;
    }
    match run(&case, &std::env::args().nth(2).expect("a directory")) {
        Ok(s) => println!("{s}"),
        Err(e) => println!("setup: {e:?}"),
    }
}
