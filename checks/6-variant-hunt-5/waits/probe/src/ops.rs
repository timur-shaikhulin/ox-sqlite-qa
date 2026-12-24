//! Calls that meet a lock, each in the same ways:
//!   refused_OP    the handler gives up at its fourth call; then no timeout;
//!                 then one of 300 ms; then the lock is free
//!   released_OP   the lock is given up at the handler's third call
//!   interrupt_OP  the handler interrupts its connection, and frees the lock
//! With "_attached" the lock's holder has the file attached.
use crate::util::*;
use rusqlite::backup::{Backup, Progress};
use rusqlite::{Connection, DropBehavior, InterruptHandle, Result};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Refuse,
    Release,
    Interrupt,
}

pub struct Shared {
    mode: Mode,
    log: Log,
    /// the lock's holder, and the statement that ends its transaction
    holder: Mutex<Option<(Connection, &'static str)>>,
    interrupt: Mutex<Option<InterruptHandle>>,
    /// a new connection's timeout; below 0: the handler
    timeout: AtomicI64,
}

impl Shared {
    fn release(&self) {
        if let Some((c, sql)) = self.holder.lock().unwrap().take() {
            self.log.push(format!("released={}", batch(&c, sql)));
            // (closed by nobody: the case is about the end of the lock)
            std::mem::forget(c);
        }
    }
}

/// Gives a connection the handler of the case.
pub fn arm(c: &mut Connection, s: &Arc<Shared>) -> Result<()> {
    if s.mode == Mode::Interrupt {
        *s.interrupt.lock().unwrap() = Some(c.get_interrupt_handle());
    }
    let s = s.clone();
    c.busy_handler(Some(move |n: i32| {
        s.log.push(n);
        match s.mode {
            Mode::Refuse => n < 3,
            Mode::Release => {
                if n == 2 {
                    s.release();
                }
                n < 9
            }
            Mode::Interrupt => {
                if n == 0 {
                    if let Some(h) = &*s.interrupt.lock().unwrap() {
                        h.interrupt();
                    }
                    s.release();
                }
                n < 9
            }
        }
    }))
}

/// A call to make under a lock.
pub struct Op {
    pub lock: Lock,
    pub call: Box<dyn FnMut() -> String>,
    /// sets the connection's timeout, which removes its handler
    pub timeout: Box<dyn Fn(u64) -> Result<()>>,
    pub last: Box<dyn FnMut() -> String>,
}

#[derive(Clone, Copy)]
pub enum Lock {
    Exclusive,
    Reader,
}

/// What is left in the end.
pub fn state(c: &Connection) -> String {
    let mut s = String::new();
    if !c.is_autocommit() {
        s = format!("commit={} ", batch(c, "COMMIT"));
    }
    let rows = val(c.query_row("SELECT count(*), max(id) FROM t", [], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    }));
    format!("{s}rows={rows} {}", text(c, "PRAGMA integrity_check"))
}

fn plain(name: &str, s: &Arc<Shared>, dir: &str) -> Result<Option<Op>> {
    // (src/sess.rs has these, with files of its own)
    if ["apply", "changeset", "patchset", "diff"].contains(&name) {
        return Ok(None);
    }
    let (db, other) = (format!("{dir}/a.db"), format!("{dir}/s.db"));
    let mut w = create(&db)?;
    let src = create(&other)?;
    src.execute_batch("INSERT INTO t(x) VALUES('s'),('s')")?;
    w.execute_batch(
        "CREATE VIRTUAL TABLE ft USING fts5(x); INSERT INTO ft VALUES('first');
         CREATE VIRTUAL TABLE rt USING rtree(id, a, b); INSERT INTO rt VALUES(1,1,2)",
    )?;
    if name == "attach" {
        w = open(":memory:")?;
        w.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x)")?;
    }
    if name == "cache_flush" {
        w.execute_batch("BEGIN; INSERT INTO t(x) VALUES('w')")?;
    }
    arm(&mut w, s)?;
    let w = Rc::new(RefCell::new(w));
    let c = w.clone();
    let mut lock = Lock::Reader;
    // a new connection for each call: it has not read the schema
    let fresh = {
        let (db, s) = (db.clone(), s.clone());
        move |f: fn(&Connection) -> String| -> String {
            let r = open(&db).and_then(|mut c| {
                arm(&mut c, &s)?;
                let t = s.timeout.load(SeqCst);
                if t >= 0 {
                    c.busy_timeout(ms(t as u64))?;
                }
                Ok(c)
            });
            match r {
                Ok(c) => f(&c),
                Err(e) => format!("open {}", err(&e)),
            }
        }
    };
    let call: Box<dyn FnMut() -> String> = match name {
        "begin_exclusive" => Box::new(move || {
            let c = c.borrow();
            let r = batch(&c, "BEGIN EXCLUSIVE");
            if r == "ok" {
                return format!("ok commit={}", batch(&c, "COMMIT"));
            }
            r
        }),
        "cache_flush" => Box::new(move || done(c.borrow().cache_flush())),
        "tx_commit" => Box::new(move || {
            let mut c = c.borrow_mut();
            let r = c.transaction().and_then(|tx| {
                tx.execute("INSERT INTO t(x) VALUES('w')", [])?;
                tx.commit()
            });
            done(r)
        }),
        "tx_drop_commit" => Box::new(move || {
            let mut c = c.borrow_mut();
            let r = c.transaction().and_then(|mut tx| {
                tx.set_drop_behavior(DropBehavior::Commit);
                tx.execute("INSERT INTO t(x) VALUES('w')", [])?;
                drop(tx);
                Ok(())
            });
            done(r)
        }),
        "savepoint_commit" => Box::new(move || {
            let mut c = c.borrow_mut();
            let r = c.savepoint().and_then(|mut outer| {
                let inner = outer.savepoint()?;
                inner.execute("INSERT INTO t(x) VALUES('w')", [])?;
                inner.commit()?;
                outer.commit()
            });
            done(r)
        }),
        "fts5_insert" => Box::new(move || batch(&c.borrow(), "INSERT INTO ft VALUES('word')")),
        "rtree_insert" => {
            Box::new(move || batch(&c.borrow(), "INSERT INTO rt SELECT max(id)+1, 5, 6 FROM rt"))
        }
        "backup_destination" => Box::new(move || {
            let mut c = c.borrow_mut();
            let r = Backup::new(&src, &mut c).and_then(|b| b.step(-1));
            val(r)
        }),
        "restore" => {
            Box::new(move || done(c.borrow_mut().restore("main", &other, None::<fn(Progress)>)))
        }
        "backup_source" => {
            lock = Lock::Exclusive;
            Box::new(move || {
                let c = c.borrow();
                let r = open(":memory:")
                    .and_then(|mut m| Backup::new(&c, &mut m).and_then(|b| b.step(-1)));
                val(r)
            })
        }
        "serialize" => {
            lock = Lock::Exclusive;
            Box::new(move || val(c.borrow_mut().serialize("main").map(|d| d.len())))
        }
        "vacuum_into" => {
            lock = Lock::Exclusive;
            let to = format!("{dir}/v.db");
            Box::new(move || {
                let _ = std::fs::remove_file(&to);
                batch(&c.borrow(), &format!("VACUUM INTO '{to}'"))
            })
        }
        "integrity_check" => {
            lock = Lock::Exclusive;
            Box::new(move || text(&c.borrow(), "PRAGMA integrity_check"))
        }
        "attach" => {
            lock = Lock::Exclusive;
            Box::new(move || {
                let c = c.borrow();
                let r = attach(&c, &db, "z");
                if r.is_ok() {
                    return format!("ok detach={}", batch(&c, "DETACH z"));
                }
                done(r)
            })
        }
        "fresh_prepare" => {
            lock = Lock::Exclusive;
            Box::new(move || fresh(|c| done(c.prepare("SELECT count(*) FROM t"))))
        }
        "fresh_table_exists" => {
            lock = Lock::Exclusive;
            Box::new(move || fresh(|c| val(c.table_exists(Some("main"), "t"))))
        }
        "fresh_column_metadata" => {
            lock = Lock::Exclusive;
            Box::new(move || fresh(|c| done(c.column_metadata(Some("main"), "t", "x"))))
        }
        _ => return Ok(None),
    };
    let t = w.clone();
    let shared = s.clone();
    let timeout = Box::new(move |n: u64| {
        shared.timeout.store(n as i64, SeqCst);
        t.borrow().busy_timeout(ms(n))
    });
    let what = name.to_string();
    let last = Box::new(move || {
        let c = w.borrow();
        let more = match &*what {
            "fts5_insert" => val(int(&c, "SELECT count(*) FROM ft WHERE ft MATCH 'word'")),
            "rtree_insert" => val(int(&c, "SELECT count(*) FROM rt WHERE a>=5")),
            _ => String::new(),
        };
        format!("autocommit={} {} {more}", c.is_autocommit(), state(&c))
    });
    Ok(Some(Op {
        lock,
        call,
        timeout,
        last,
    }))
}

fn hold(db: &str, lock: Lock, by_attach: bool) -> Result<(Connection, &'static str)> {
    let c = opened(db, by_attach)?;
    match lock {
        Lock::Exclusive => c.execute_batch("BEGIN EXCLUSIVE")?,
        Lock::Reader => begin_read(&c)?,
    }
    Ok((c, "ROLLBACK"))
}

pub fn case(name: &str, dir: &str) -> Result<Option<String>> {
    let (rest, by_attach) = match name.strip_suffix("_attached") {
        Some(r) => (r, true),
        None => (name, false),
    };
    let (mode, op) = match rest.split_once('_') {
        Some(("refused", op)) => (Mode::Refuse, op),
        Some(("released", op)) => (Mode::Release, op),
        Some(("interrupt", op)) => (Mode::Interrupt, op),
        _ => return Ok(None),
    };
    let s = Arc::new(Shared {
        mode,
        log: Log::default(),
        holder: Mutex::new(None),
        interrupt: Mutex::new(None),
        timeout: AtomicI64::new(-1),
    });
    let made = plain(op, &s, dir)?;
    #[cfg(feature = "with_session")]
    let made = match made {
        None => crate::sess::op(op, &s, dir)?,
        made => made,
    };
    let Some(mut o) = made else { return Ok(None) };
    let holder = hold(&format!("{dir}/a.db"), o.lock, by_attach)?;
    *s.holder.lock().unwrap() = Some(holder);
    let mut out = vec![(o.call)(), s.log.take()];
    (o.timeout)(0)?;
    if mode == Mode::Refuse {
        out.push(format!("at_once={}", (o.call)()));
        (o.timeout)(300)?;
        let start = Instant::now();
        let r = (o.call)();
        let t = start.elapsed().as_millis();
        eprintln!("note: {t} ms of 300");
        // (a slow machine only makes it longer)
        out.push(format!("timed={r} waited={}", (250..6000).contains(&t)));
        s.release();
    }
    out.push(format!("then={}", (o.call)()));
    out.push((o.last)());
    Ok(Some(out.join(" ")))
}
