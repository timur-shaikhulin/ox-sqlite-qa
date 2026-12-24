//! Changesets through streams, the hooks beside them, and what they cost.
#[path = "../util.rs"]
mod util;

use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::hooks::{Action, PreUpdateCase};
use rusqlite::session::{
    concat_strm, invert_strm, Changegroup, Changeset, ChangesetItem, ChangesetIter, ConflictAction,
    ConflictType, Session,
};
use rusqlite::{Connection, Result};
use std::io::{Error as IoError, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::Arc;
use util::*;

const TABLES: &str = "CREATE TABLE a(id INTEGER PRIMARY KEY, x);
     CREATE TABLE b(id INTEGER PRIMARY KEY, x)";

fn target() -> Result<Connection> {
    let c = memory()?;
    c.execute_batch(TABLES)?;
    Ok(c)
}

/// The changes of `sql`, as a changeset and as its bytes.
fn changes(sql: &str) -> Result<(Changeset, Vec<u8>)> {
    let c = target()?;
    let mut s = Session::new(&c)?;
    s.attach::<&str>(None)?;
    c.execute_batch(sql)?;
    let mut bytes = Vec::new();
    s.changeset_strm(&mut bytes)?;
    Ok((s.changeset()?, bytes))
}

const SMALL: &str = "INSERT INTO a VALUES(1, 'x'), (2, NULL); INSERT INTO b VALUES(1, 2.5)";
/// (longer than the pieces of 1024 bytes that SQLite reads and writes)
const LARGE: &str = "INSERT INTO a VALUES(1, 'x');
     INSERT INTO b VALUES(1, printf('%.*c', 9000, 'z')), (2, printf('%.*c', 9000, 'y'))";

/// Gives `data`, but answers its call number `at` with an error.
struct Odd<'a> {
    data: &'a [u8],
    at: usize,
    kind: ErrorKind,
    calls: usize,
}

impl Read for Odd<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.calls += 1;
        if self.calls == self.at {
            return Err(IoError::from(self.kind));
        }
        self.data.read(buf)
    }
}

/// Takes what it is given, but refuses its call number `at`.
struct Sink {
    taken: usize,
    calls: usize,
    at: usize,
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.calls += 1;
        if self.calls == self.at {
            return Err(IoError::from(ErrorKind::StorageFull));
        }
        self.taken += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn describe(i: &ChangesetItem) -> Result<String> {
    let op = i.op()?;
    let n = op.number_of_columns() as usize;
    let pk = i.pk()?;
    let mut v = vec![format!("{} {:?} {pk:?}", op.table_name(), op.code())];
    for k in 0..n {
        let old = i.old_value(k).map(|v| v.data_type());
        let new = i.new_value(k).map(|v| v.data_type());
        v.push(format!("{}/{}", val(old), val(new)));
    }
    Ok(v.join(" "))
}

fn listed(it: &mut ChangesetIter<'_>) -> String {
    let mut v = Vec::new();
    loop {
        match it.next() {
            Ok(Some(i)) => v.push(val(describe(i))),
            Ok(None) => break,
            Err(e) => {
                v.push(full(&e));
                break;
            }
        }
    }
    v.join(" ; ")
}

fn streams(case: &str) -> Result<Option<String>> {
    let (cs, bytes) = changes(SMALL)?;
    let (_, large) = changes(LARGE)?;
    Ok(Some(match case {
        "iterate_changeset" => listed(&mut cs.iter()?),
        "iterate_stream" => {
            let mut data = &bytes[..];
            let input: &mut dyn Read = &mut data;
            let r = match ChangesetIter::start_strm(&input) {
                Ok(mut it) => listed(&mut it),
                Err(e) => full(&e),
            };
            r
        }
        "stream_in_two_reads" => {
            let (a, b) = bytes.split_at(bytes.len() / 2);
            let mut g = Changegroup::new()?;
            let r = val(g.add_stream(&mut a.chain(b)));
            let out = g.output()?;
            let r2 = listed(&mut out.iter()?);
            format!("{r} {r2}")
        }
        "stream_reader_interrupted_once" => {
            let odd = |at| Odd {
                data: &large,
                at,
                kind: ErrorKind::Interrupted,
                calls: 0,
            };
            let mut v = Vec::new();
            for at in [1, 2] {
                let mut g = Changegroup::new()?;
                v.push(val(g.add_stream(&mut odd(at))));
                v.push(val(invert_strm(&mut odd(at), &mut Vec::new())));
                let c = target()?;
                let none = None::<fn(&str) -> bool>;
                let act = |_, _: &ChangesetItem| ConflictAction::SQLITE_CHANGESET_ABORT;
                v.push(val(c.apply_strm(&mut odd(at), none, act)));
                v.push(val(int(&c, "SELECT count(*) FROM b")));
            }
            v.join(" ; ")
        }
        "stream_reader_fails_late" => {
            let l = log();
            let l1 = l.clone();
            let mut odd = Odd {
                data: &large,
                at: 4,
                kind: ErrorKind::Other,
                calls: 0,
            };
            let c = target()?;
            let filter = move |t: &str| {
                push(&l1, t);
                true
            };
            let act = |_, _: &ChangesetItem| ConflictAction::SQLITE_CHANGESET_ABORT;
            let r = val(c.apply_strm(&mut odd, Some(filter), act));
            let left = val(int(&c, "SELECT count(*) FROM a"));
            format!("{r} filter={} rows={left}", take(&l))
        }
        "stream_writer_fails_second_time" => {
            let mut v = Vec::new();
            let sink = || Sink {
                taken: 0,
                calls: 0,
                at: 2,
            };
            let c = target()?;
            let mut s = Session::new(&c)?;
            s.attach::<&str>(None)?;
            c.execute_batch(LARGE)?;
            v.push(val(s.changeset_strm(&mut sink())));
            v.push(val(s.patchset_strm(&mut sink())));
            v.push(val(invert_strm(&mut &large[..], &mut sink())));
            let mut g = Changegroup::new()?;
            g.add_stream(&mut &large[..])?;
            v.push(val(g.output_strm(&mut sink())));
            v.join(" ; ")
        }
        "stream_writer_of_nothing" => {
            let mut sink = Sink {
                taken: 0,
                calls: 0,
                at: 0,
            };
            let c = target()?;
            let mut s = Session::new(&c)?;
            s.attach::<&str>(None)?;
            let r = val(s.changeset_strm(&mut sink));
            let mut none = std::io::empty();
            let r2 = val(concat_strm(&mut none, &mut std::io::empty(), &mut sink));
            format!("{r} {r2} taken={}", sink.taken)
        }
        "stream_cut_anywhere" => {
            let mut v = Vec::new();
            for n in 0..bytes.len() {
                let c = target()?;
                let none = None::<fn(&str) -> bool>;
                let act = |_, _: &ChangesetItem| ConflictAction::SQLITE_CHANGESET_ABORT;
                let a = c.apply_strm(&mut &bytes[..n], none, act);
                let i = invert_strm(&mut &bytes[..n], &mut Vec::new());
                let g = Changegroup::new()?.add_stream(&mut &bytes[..n]);
                let code = |r: Result<()>| match r {
                    Ok(()) => 0,
                    Err(e) => e.sqlite_extended_error_code().unwrap_or(-1),
                };
                let left = int(&c, "SELECT count(*) FROM a")?;
                v.push(format!("{},{},{},{left}", code(a), code(i), code(g)));
            }
            v.join(" ")
        }
        "changeset_column_out_of_range" => {
            let mut it = cs.iter()?;
            match it.next()? {
                None => "no item".to_string(),
                Some(i) => {
                    let mut v = Vec::new();
                    for k in [2, 1 << 31, usize::MAX] {
                        v.push(val(i.new_value(k).map(|v| v.data_type())));
                        v.push(val(i.old_value(k).map(|v| v.data_type())));
                        v.push(val(i.conflict(k).map(|v| v.data_type())));
                    }
                    v.push(val(i.fk_conflicts()));
                    v.join(" ; ")
                }
            }
        }
        "changeset_column_over_32_bits" => {
            let mut it = cs.iter()?;
            match it.next()? {
                None => "no item".to_string(),
                Some(i) => val(i.new_value(1 << 32).map(|v| v.data_type())),
            }
        }
        _ => return Ok(None),
    }))
}

/// Counters of the commits and rollbacks that the hooks see.
fn hooked(c: &mut Connection) -> Result<(Arc<AtomicI64>, Arc<AtomicI64>)> {
    let (a, b) = (Arc::new(AtomicI64::new(0)), Arc::new(AtomicI64::new(0)));
    let (a1, b1) = (a.clone(), b.clone());
    c.commit_hook(Some(move || {
        a1.fetch_add(1, SeqCst);
        false
    }))?;
    c.rollback_hook(Some(move || {
        b1.fetch_add(1, SeqCst);
    }))?;
    Ok((a, b))
}

fn applied(case: &str) -> Result<Option<String>> {
    let (cs, _) = changes(SMALL)?;
    let (empty, _) = changes("SELECT 1")?;
    let mut c = target()?;
    let none = None::<fn(&str) -> bool>;
    let abort = |_: ConflictType, _: &ChangesetItem| ConflictAction::SQLITE_CHANGESET_ABORT;
    let unwinds =
        |_: ConflictType, _: &ChangesetItem| -> ConflictAction { panic!("in the callback") };
    let replace = |_: ConflictType, _: &ChangesetItem| ConflictAction::SQLITE_CHANGESET_REPLACE;
    let r = match case {
        "apply_hooks_done" => {
            let h = hooked(&mut c)?;
            (val(c.apply(&cs, none, abort)), h)
        }
        "apply_hooks_nothing" => {
            let h = hooked(&mut c)?;
            (val(c.apply(&empty, none, abort)), h)
        }
        "apply_hooks_filtered_out" => {
            let h = hooked(&mut c)?;
            (val(c.apply(&cs, Some(|_: &str| false), abort)), h)
        }
        "apply_hooks_aborted" => {
            c.execute_batch("INSERT INTO b VALUES(1, 'here')")?;
            let h = hooked(&mut c)?;
            (val(c.apply(&cs, none, abort)), h)
        }
        "apply_hooks_conflict_callback_unwinds" => {
            c.execute_batch("INSERT INTO b VALUES(1, 'here')")?;
            let h = hooked(&mut c)?;
            (val(c.apply(&cs, none, unwinds)), h)
        }
        "apply_hooks_replaced" => {
            c.execute_batch("INSERT INTO b VALUES(1, 'here')")?;
            let h = hooked(&mut c)?;
            (val(c.apply(&cs, none, replace)), h)
        }
        "apply_hooks_in_transaction_aborted" => {
            c.execute_batch("INSERT INTO b VALUES(1, 'here'); BEGIN; INSERT INTO a VALUES(9, 9)")?;
            let h = hooked(&mut c)?;
            let r = val(c.apply(&cs, none, abort));
            (format!("{r} open={}", !c.is_autocommit()), h)
        }
        "apply_commit_hook_refuses" => {
            c.commit_hook(Some(|| true))?;
            let r = val(c.apply(&cs, none, abort));
            c.commit_hook(None::<fn() -> bool>)?;
            (format!("{r} open={}", !c.is_autocommit()), hooked(&mut c)?)
        }
        "apply_foreign_key_left" => {
            c.execute_batch(
                "CREATE TABLE p(id INTEGER PRIMARY KEY); DROP TABLE b;
                 CREATE TABLE b(id INTEGER PRIMARY KEY REFERENCES p(id), x);
                 PRAGMA foreign_keys=1",
            )?;
            let h = hooked(&mut c)?;
            (val(c.apply(&cs, none, abort)), h)
        }
        _ => return Ok(None),
    };
    let (text, (commits, rollbacks)) = r;
    let rows = (
        int(&c, "SELECT count(*) FROM a")?,
        int(&c, "SELECT count(*) FROM b")?,
    );
    Ok(Some(format!(
        "{text} commits={} rollbacks={} rows={rows:?}",
        commits.load(SeqCst),
        rollbacks.load(SeqCst)
    )))
}

fn preupdate(case: &str) -> Result<Option<String>> {
    let mut c = target()?;
    c.execute_batch("INSERT INTO a VALUES(1, 'x'), (2, x'00')")?;
    let l = log();
    let l1 = l.clone();
    Ok(Some(match case {
        "preupdate_columns" => {
            let hook = move |a: Action, db: &str, table: &str, case: &PreUpdateCase| {
                let mut v = vec![format!("{a:?} {db} {table}")];
                match case {
                    PreUpdateCase::Insert(n) => {
                        v.push(format!("{} {}", n.get_column_count(), n.get_new_row_id()));
                        for i in [-1, 0, 1, 2, 3] {
                            v.push(val(n.get_new_column_value(i)));
                        }
                    }
                    PreUpdateCase::Delete(o) => {
                        v.push(format!("{} {}", o.get_query_depth(), o.get_old_row_id()));
                        for i in [-1, 0, 1, 2] {
                            v.push(val(o.get_old_column_value(i)));
                        }
                    }
                    PreUpdateCase::Update {
                        old_value_accessor: o,
                        new_value_accessor: n,
                    } => {
                        v.push(format!("{} {}", o.get_old_row_id(), n.get_new_row_id()));
                        for i in [0, 1, 2] {
                            v.push(val(o.get_old_column_value(i)));
                            v.push(val(n.get_new_column_value(i)));
                        }
                    }
                    _ => v.push("other".to_string()),
                }
                push(&l1, v.join(" "));
            };
            c.preupdate_hook(Some(hook))?;
            c.execute_batch(
                "INSERT INTO a VALUES(3, 1.5); UPDATE a SET id = 7, x = NULL WHERE id = 1;
                 ALTER TABLE a ADD COLUMN y DEFAULT 5; UPDATE a SET x = 0 WHERE id = 2;
                 REPLACE INTO a VALUES(2, 'new', 6); DELETE FROM a WHERE id = 3; DELETE FROM a;
                 CREATE TABLE w(k TEXT PRIMARY KEY, v) WITHOUT ROWID;
                 INSERT INTO w VALUES('k', 'v'); UPDATE w SET v = 1; DELETE FROM w",
            )?;
            take(&l)
        }
        _ => return Ok(None),
    }))
}

fn timed(case: &str) -> Result<Option<String>> {
    const ROWS: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n
         WHERE i < 100) INSERT INTO a SELECT i, zeroblob(1000000) FROM n";
    Ok(Some(match case {
        // rusqlite asks SQLite for a column's value only when the hook does
        "time_preupdate_hook_reads_rowid" => {
            let mut c = target()?;
            c.execute_batch(ROWS)?;
            let sum = Arc::new(AtomicI64::new(0));
            let s = sum.clone();
            let hook = move |_: Action, _: &str, _: &str, case: &PreUpdateCase| {
                if let PreUpdateCase::Delete(o) = case {
                    s.fetch_add(o.get_old_row_id(), SeqCst);
                }
            };
            c.preupdate_hook(Some(hook))?;
            let r =
                best(|| c.execute_batch("SAVEPOINT s; DELETE FROM a; ROLLBACK TO s; RELEASE s"))?;
            assert_eq!(sum.load(SeqCst), 3 * 5050);
            r
        }
        "time_changeset_items_named" => {
            let (cs, _) = changes(ROWS)?;
            best(|| {
                let mut it = cs.iter()?;
                let mut n = 0;
                while let Some(i) = it.next()? {
                    n += i.op()?.number_of_columns();
                }
                assert_eq!(n, 200);
                Ok(())
            })?
        }
        // (smaller and more, so that the original needs over 50 ms)
        "time_long_changeset_items" => {
            let (cs, _) = changes(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n
                 WHERE i < 20000) INSERT INTO a SELECT i, zeroblob(5000) FROM n",
            )?;
            best(|| {
                let mut n = 0;
                for _ in 0..20 {
                    let mut it = cs.iter()?;
                    while let Some(i) = it.next()? {
                        n += i.op()?.number_of_columns();
                    }
                }
                assert_eq!(n, 800_000);
                Ok(())
            })?
        }
        _ => return Ok(None),
    }))
}

fn run(case: &str, _: &Path) -> Result<Option<String>> {
    for f in [timed, applied, preupdate, streams] {
        if let Some(s) = f(case)? {
            return Ok(Some(s));
        }
    }
    Ok(None)
}

fn main() {
    main_with(run);
}
