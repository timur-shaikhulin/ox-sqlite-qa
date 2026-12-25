//! What OxSmith, who fixes the bugs, has found, one case per run:
//! `finds-probe CASE DIR` prints one line. The original opens its files with
//! the VFS named in QA_VFS (see run.sh), ox-rusqlite with its default; where a
//! case names a VFS, both engines get the same one.
//! Exit 3: a step that is not the one under test failed.
#[allow(dead_code)]
mod tools; // (the fifth variant hunt's; run.sh copies it here)
use rusqlite::{Connection, Result};
use std::time::{Duration, Instant};
use tools::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !std::path::Path::new(&args[2]).is_dir() {
        broken("no directory");
    }
    let db = format!("{}/a.db", args[2]);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&args[1], &args[2], &db)));
    let text = match r {
        Ok(Ok(s)) => s,
        Ok(Err(e)) if is_forked() => err(&e),
        Ok(Err(e)) => broken(&err(&e)),
        Err(_) if is_forked() => "panic".to_string(),
        Err(_) => std::process::exit(101),
    };
    if is_forked() {
        end(&text);
    }
    println!("{}", text.replace(['\t', '\n'], " "));
}

/// What a call gives, and whether it came at once: a wait is 300 ms or more.
fn timed(f: impl FnOnce() -> String) -> String {
    let start = Instant::now();
    let r = f();
    let how = if start.elapsed() < Duration::from_millis(200) { "at once" } else { "after a wait" };
    format!("{r} {how}")
}

/// The error with its message.
fn told(r: Result<()>) -> String {
    match r {
        Ok(()) => "ok".into(),
        Err(e) => format!("{} {e}", err(&e)),
    }
}

/// A connection that reads the file and goes on with that.
fn reader(db: &str) -> Result<Connection> {
    let r = open(db)?;
    r.execute_batch("BEGIN")?;
    r.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))?;
    Ok(r)
}

fn run(case: &str, dir: &str, db: &str) -> Result<String> {
    Ok(match case {
        "control_version" => {
            let c = open(db)?;
            get(&c, "SELECT sqlite_version()")
        }

        // 186: five rows into a full-text table
        "fts_count_alone" => fts(db, false, false)?,
        "fts_count_beside_reader" => fts(db, false, true)?,
        "fts_count_with_busy_handler" => fts(db, true, false)?,

        // 187: an ABORT where the table has a FAIL too
        "raise_abort_alone" => raise(db, false)?,
        "raise_abort_beside_reader" => raise(db, true)?,

        // 188: a DROP TABLE that a deferred foreign key refuses
        "refused_drop_count" => refused_drop(db, false)?,
        "refused_drop_count_with_busy_handler" => refused_drop(db, true)?,

        // 206: a name that is new, while another connection commits
        "new_table_while_locked" => new_name(db, "SELECT count(*) FROM t2")?,
        "new_column_while_locked" => new_name(db, "SELECT c FROM t")?,
        "new_index_while_locked" => new_name(db, "SELECT * FROM t INDEXED BY ti")?,

        // 207: a database that was deleted while a connection was open to it
        "deleted_and_made_again" => {
            let old = open(db)?;
            old.execute_batch("CREATE TABLE t(x)")?;
            io("remove", std::fs::remove_file(db));
            let new = open(db)?;
            if get(&new, "PRAGMA journal_mode=WAL") != "wal" {
                broken("journal_mode=WAL refused");
            }
            new.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1)")?;
            let before = insert(&new);
            // (its answer is not compared: neither engine's is of use)
            let _ = count(&old);
            let after = insert(&new);
            drop(old);
            format!("before={before} after={after} old_closed={} {}", insert(&new), rows_ok(Ok(new)))
        }

        // 208: DROP ... IF EXISTS of what another connection has dropped
        "drop_of_dropped_beside_reader" => {
            let (a, b) = (open(db)?, open(db)?);
            a.execute_batch("CREATE TABLE t(x); CREATE TABLE gone(x)")?;
            a.busy_timeout(Duration::from_millis(300))?;
            count(&a);
            b.execute_batch("DROP TABLE gone")?;
            let r = reader(db)?;
            let drop_it = timed(|| told(a.execute_batch("DROP TABLE IF EXISTS gone")));
            r.execute_batch("COMMIT")?;
            drop_it
        }

        // 211: a child ends the connection it has from its parent
        "child_closes_after_parents_end" => orphan(dir, db, false, false)?,
        "child_closes_after_parents_many_commits" => orphan(dir, db, true, false)?,
        "child_writes_after_parents_many_commits" => orphan(dir, db, true, true)?,
        "child_closes_after_others_commits" => {
            make(db, true);
            let p = fork_as(dir, "parent");
            if p == 0 {
                let c = open(db)?;
                insert(&c);
                if fork_as(dir, "child") == 0 {
                    wait_flag(dir, "others");
                    drop(c);
                    end("closed");
                }
                drop(c);
                end("ended");
            }
            let mut all = said(dir, "parent");
            reap(p);
            for i in 0..3 {
                all += &format!(" {}", alone(dir, &format!("other{i}"), || open_and(open(db), insert)));
            }
            flag(dir, "others");
            format!("{all} child={} {}", said(dir, "child"), last(dir, db))
        }

        // 213: a child reads by its parent's connection, vfs=unix
        "child_reads_in_parents_transaction" => {
            make(db, false);
            let p = fork_as(dir, "parent");
            if p == 0 {
                let c = open_unix(db)?;
                count(&c);
                if fork_as(dir, "child") == 0 {
                    wait_flag(dir, "begun");
                    let n = count(&c);
                    std::mem::forget(c);
                    end(&n);
                }
                c.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (5)")?;
                flag(dir, "begun");
                wait_flag(dir, "third");
                let r = sql(&c, "COMMIT");
                end(&r);
            }
            // (it may be refused; it may not be let in)
            let child = said(dir, "child");
            let third = alone(dir, "third", || open_and(open_unix(db), insert));
            flag(dir, "third");
            let commit = said(dir, "parent");
            reap(p);
            // (the parent's row is 5, the third process's is 9)
            let rows = alone(dir, "rows", || open_and(open(db), |c| get(c, "SELECT group_concat(x) FROM t")));
            format!("child={child} third={third} commit={commit} {} rows={rows}", last(dir, db))
        }

        // 189: milliseconds of 6000 inserts beside 3000 open connections
        "time_inserts_beside_connections" => {
            let c = open(db)?;
            c.execute_batch("PRAGMA synchronous=OFF; CREATE TABLE t(x)")?;
            let mut others = Vec::new();
            for _ in 0..std::env::var("QA_OTHERS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000) {
                let o = open(db)?;
                count(&o);
                others.push(o);
            }
            let mut st = c.prepare("INSERT INTO t VALUES (?1)")?;
            let start = Instant::now();
            for i in 0..6000 {
                st.execute([i])?;
            }
            start.elapsed().as_millis().to_string()
        }
        _ => broken("no such case"),
    })
}

fn last(dir: &str, db: &str) -> String {
    format!("last={}", alone(dir, "last", || rows_ok(open(db))))
}

fn fts(db: &str, handler: bool, beside: bool) -> Result<String> {
    let mut c = open(db)?;
    if handler {
        c.busy_handler(Some(|_| true))?;
    } else {
        c.busy_timeout(Duration::from_secs(5))?;
    }
    c.execute_batch("CREATE VIRTUAL TABLE f USING fts5(t)")?;
    let other = if beside {
        let r = reader(db)?;
        // (it reads for a while, and the write waits for its end)
        Some(std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            sql(&r, "COMMIT")
        }))
    } else {
        None
    };
    let n = c.execute("INSERT INTO f VALUES ('a'),('b'),('c'),('d'),('e')", [])?;
    if let Some(t) = other {
        if t.join().ok().as_deref() != Some("ok") {
            broken("the reader");
        }
    }
    Ok(format!("execute={n} changes={} rows={}", c.changes(), get(&c, "SELECT count(*) FROM f")))
}

fn raise(db: &str, beside: bool) -> Result<String> {
    let c = open(db)?;
    c.busy_timeout(Duration::from_millis(300))?;
    c.execute_batch(
        "CREATE TABLE t(x);
         CREATE TRIGGER a BEFORE INSERT ON t WHEN new.x < 0 BEGIN SELECT RAISE(ABORT, 'negative'); END;
         CREATE TRIGGER f BEFORE INSERT ON t WHEN new.x > 9 BEGIN SELECT RAISE(FAIL, 'too big'); END;",
    )?;
    let r = if beside { Some(reader(db)?) } else { None };
    let s = timed(|| told(c.execute("INSERT INTO t VALUES (-1)", []).map(|_| ())));
    drop(r);
    Ok(s)
}

fn refused_drop(db: &str, handler: bool) -> Result<String> {
    let mut c = open(db)?;
    c.execute_batch(
        "PRAGMA foreign_keys=1;
         CREATE TABLE p(id INTEGER PRIMARY KEY);
         CREATE TABLE q(p REFERENCES p DEFERRABLE INITIALLY DEFERRED);
         INSERT INTO p VALUES (1), (2), (3); INSERT INTO q VALUES (2);",
    )?;
    if handler {
        c.busy_handler(Some(|_| true))?;
    }
    c.execute_batch("CREATE TABLE z(x)")?;
    let before = c.total_changes();
    let r = sql(&c, "DROP TABLE p");
    Ok(format!("{r} total_changes=+{} rows={}", c.total_changes() - before, get(&c, "SELECT count(*) FROM p")))
}

fn new_name(db: &str, query: &str) -> Result<String> {
    let (a, b) = (open(db)?, open(db)?);
    a.busy_timeout(Duration::from_secs(10))?;
    a.execute_batch("CREATE TABLE t(a)")?;
    count(&a);
    b.execute_batch("CREATE TABLE t2(x); ALTER TABLE t ADD COLUMN c; CREATE INDEX ti ON t(a); BEGIN EXCLUSIVE")?;
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        sql(&b, "COMMIT")
    });
    let r = timed(|| told(a.prepare(query).map(|_| ())));
    let commit = t.join().unwrap_or_else(|_| broken("the other thread"));
    Ok(format!("{r}; the other's commit: {commit}; again: {}", told(a.prepare(query).map(|_| ()))))
}

/// A process that has a database open forks, writes three or `many` more
/// rows, and ends without closing. Then the child inserts by the connection, or not, and
/// closes it.
fn orphan(dir: &str, db: &str, many: bool, writes: bool) -> Result<String> {
    make(db, true);
    let p = fork_as(dir, "parent");
    if p == 0 {
        let c = open(db)?;
        insert(&c);
        let me = std::process::id();
        if fork_as(dir, "child") == 0 {
            wait_orphaned(me);
            let r = if writes { insert(&c) } else { "closed".into() };
            drop(c);
            end(&r);
        }
        if many {
            // (the log is copied into the database on the way)
            for i in 0..60 {
                c.execute(
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<400)
                     INSERT INTO t SELECT printf('%0100d', ?1 * 1000 + i) FROM n",
                    [i],
                )?;
            }
            c.execute_batch("CREATE INDEX ti ON t(x)")?;
        } else {
            for _ in 0..3 {
                insert(&c);
            }
        }
        let n = count(&c);
        end(&format!("parent={n}"));
    }
    let parent = said(dir, "parent");
    reap(p);
    let child = said(dir, "child");
    Ok(format!("{parent} child={child} {}", last(dir, db)))
}
