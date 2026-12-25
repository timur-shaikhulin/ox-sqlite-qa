use crate::util::*;
use fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::session::{Changeset, Changegroup, ConflictAction, ConflictType, Session};
use rusqlite::{Connection, Result};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const CASES: &[&str] = &[
    "sess_new_with_name_attach_diff",
    "sess_table_filter_enable_indirect_empty",
    "sess_iter_op_pk_old_new_values",
    "sess_conflict_and_fk_conflicts",
    "sess_changeset_invert_and_concat",
    "sess_changegroup_add_and_output",
    "sess_changeset_patchset_strm_tiny_chunks",
    "sess_invert_concat_strm_tiny_chunks",
    "sess_changegroup_strm_tiny_chunks",
    "sess_apply_strm_chunks_and_filter",
    "sess_strm_io_errors",
    "sess_apply_abort_rollback",
];

struct ChunkedReader {
    data: Vec<u8>,
    pos: usize,
    chunk: usize,
    interrupt_at: Option<usize>,
    fail_at: Option<usize>,
    interrupted_done: bool,
}

impl ChunkedReader {
    fn new(data: Vec<u8>, chunk: usize) -> Self {
        Self {
            data,
            pos: 0,
            chunk: chunk.max(1),
            interrupt_at: None,
            fail_at: None,
            interrupted_done: false,
        }
    }
    fn with_interrupt(mut self, at: usize) -> Self {
        self.interrupt_at = Some(at);
        self
    }
    fn with_fail(mut self, at: usize) -> Self {
        self.fail_at = Some(at);
        self
    }
}

impl Read for ChunkedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(f) = self.fail_at {
            if self.pos >= f {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "read fail"));
            }
        }
        if let Some(ia) = self.interrupt_at {
            if !self.interrupted_done && self.pos >= ia {
                self.interrupted_done = true;
                return Err(io::Error::new(io::ErrorKind::Interrupted, "eintr"));
            }
        }
        let rem = self.data.len().saturating_sub(self.pos);
        let n = rem.min(self.chunk).min(buf.len());
        if n > 0 {
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
        }
        Ok(n)
    }
}

struct ChunkedWriter {
    buf: Vec<u8>,
    chunk: usize,
    fail_after_bytes: Option<usize>,
}

impl ChunkedWriter {
    fn new(chunk: usize) -> Self {
        Self {
            buf: Vec::new(),
            chunk: chunk.max(1),
            fail_after_bytes: None,
        }
    }
    fn with_fail(mut self, at: usize) -> Self {
        self.fail_after_bytes = Some(at);
        self
    }
}

impl Write for ChunkedWriter {
    fn write(&mut self, src: &[u8]) -> io::Result<usize> {
        if let Some(f) = self.fail_after_bytes {
            if self.buf.len() >= f {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "write fail"));
            }
        }
        let n = src.len().min(self.chunk);
        self.buf.extend_from_slice(&src[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn dump_changeset(cs: &Changeset) -> Result<String> {
    let mut it = cs.iter()?;
    let mut entries = Vec::new();
    while let Some(item) = it.next()? {
        let op = item.op()?;
        let nc = op.number_of_columns() as usize;
        let pk = item.pk()?.to_vec();
        let mut olds = Vec::new();
        let mut news = Vec::new();
        for i in 0..nc {
            olds.push(match item.old_value(i) {
                Ok(v) => format!("{v:?}"),
                Err(e) => full(&e),
            });
            news.push(match item.new_value(i) {
                Ok(v) => format!("{v:?}"),
                Err(e) => full(&e),
            });
        }
        entries.push(format!(
            "{}:{:?}:ind={}:pk={pk:?}:old=[{}]:new=[{}]",
            op.table_name(),
            op.code(),
            op.indirect(),
            olds.join(","),
            news.join(",")
        ));
    }
    entries.sort();
    Ok(entries.join(";"))
}

fn setup_sample() -> Result<(Connection, Changeset, Changeset)> {
    let c = memory()?;
    c.execute_batch(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b INT, c BLOB);
         INSERT INTO t VALUES(1,'init',10,x'0102'),(2,'del',20,x'ff');",
    )?;
    let mut s = Session::new(&c)?;
    s.attach(None::<&str>)?;
    c.execute_batch(
        "INSERT INTO t VALUES(3,'new',30,x'aabbcc');
         UPDATE t SET a='upd' WHERE id=1;
         DELETE FROM t WHERE id=2;",
    )?;
    let cs = s.changeset()?;
    let ps = s.patchset()?;
    drop(s);
    Ok((c, cs, ps))
}

pub fn run(case: &str, _dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "sess_new_with_name_attach_diff" => {
            let c = memory()?;
            c.execute_batch(
                "ATTACH ':memory:' AS fromdb;
                 CREATE TABLE main.t(id INTEGER PRIMARY KEY, v TEXT);
                 CREATE TABLE main.u(id INTEGER PRIMARY KEY, v INT);
                 CREATE TABLE fromdb.t(id INTEGER PRIMARY KEY, v TEXT);
                 INSERT INTO main.t VALUES(1,'same'),(2,'new'),(4,'ins');
                 INSERT INTO fromdb.t VALUES(1,'same'),(2,'old'),(3,'gone');",
            )?;
            let mut s = Session::new_with_name(&c, "main")?;
            let r_diff = val(s.diff("fromdb", "t"));
            let r_diff_bad = val(s.diff("nosuchdb", "t"));
            let cs = s.changeset()?;
            let dumped = dump_changeset(&cs)?;

            let mut s2 = Session::new_with_name(&c, "main")?;
            s2.attach(Some("u"))?;
            c.execute_batch("INSERT INTO t VALUES(9,'skip'); INSERT INTO u VALUES(1,100);")?;
            let cs2 = s2.changeset()?;
            let dumped2 = dump_changeset(&cs2)?;
            format!("diff={r_diff} bad={r_diff_bad} d1=[{dumped}] d2=[{dumped2}]")
        }
        "sess_table_filter_enable_indirect_empty" => {
            let c = memory()?;
            c.execute_batch(
                "CREATE TABLE a(id INTEGER PRIMARY KEY, x INT);
                 CREATE TABLE b(id INTEGER PRIMARY KEY, x INT);",
            )?;
            let mut s = Session::new(&c)?;
            s.table_filter(Some(|name: &str| name == "a"));
            let e0 = s.is_enabled();
            let emp0 = s.is_empty();
            s.set_enabled(false);
            let e1 = s.is_enabled();
            c.execute("INSERT INTO a VALUES(1,1)", [])?;
            let emp1 = s.is_empty();
            s.set_enabled(true);
            let ind0 = s.is_indirect();
            s.set_indirect(true);
            let ind1 = s.is_indirect();
            c.execute_batch("INSERT INTO a VALUES(2,2); INSERT INTO b VALUES(3,3);")?;
            let emp2 = s.is_empty();
            s.set_indirect(false);
            c.execute("UPDATE a SET x=20 WHERE id=2", [])?;
            let cs = s.changeset()?;
            let d = dump_changeset(&cs)?;
            s.table_filter(None::<fn(&str) -> bool>);
            format!("en={e0},{e1} ind={ind0},{ind1} emp={emp0},{emp1},{emp2} d=[{d}]")
        }
        "sess_iter_op_pk_old_new_values" => {
            let (_c, cs, ps) = setup_sample()?;
            let d_cs = dump_changeset(&cs)?;
            let d_ps = dump_changeset(&ps)?;
            format!("cs=[{d_cs}] ps=[{d_ps}]")
        }
        "sess_conflict_and_fk_conflicts" => {
            let c1 = memory()?;
            let c2 = memory()?;
            let schema = "PRAGMA foreign_keys=ON;
                CREATE TABLE p(id INTEGER PRIMARY KEY);
                CREATE TABLE ch(id INTEGER PRIMARY KEY, pid INT REFERENCES p(id), val TEXT);
                INSERT INTO p VALUES(1),(2);
                INSERT INTO ch VALUES(10,1,'a');";
            c1.execute_batch(schema)?;
            c2.execute_batch(schema)?;

            let mut s = Session::new(&c1)?;
            s.attach(None::<&str>)?;
            c1.execute_batch(
                "UPDATE ch SET val='from1' WHERE id=10;
                 INSERT INTO ch VALUES(20,2,'new1');
                 DELETE FROM ch WHERE id=10;
                 DELETE FROM p WHERE id=1;",
            )?;
            let cs = s.changeset()?;

            c2.execute_batch(
                "UPDATE ch SET val='from2' WHERE id=10;
                 INSERT INTO ch VALUES(20,2,'new2');
                 INSERT INTO ch VALUES(30,1,'extra');",
            )?;
            let clogs = Arc::new(Mutex::new(Vec::<String>::new()));
            let clogs2 = clogs.clone();
            let r_app = val(c2.apply(&cs, None::<fn(&str) -> bool>, move |ct, item| {
                let nc = item.op().map(|o| o.number_of_columns() as usize).unwrap_or(0);
                let mut cvals = Vec::new();
                if matches!(ct, ConflictType::SQLITE_CHANGESET_DATA | ConflictType::SQLITE_CHANGESET_CONFLICT) {
                    for i in 0..nc {
                        cvals.push(match item.conflict(i) {
                            Ok(v) => format!("{v:?}"),
                            Err(e) => full(&e),
                        });
                    }
                    let oor = item.conflict(nc).map(|_| "ok".to_string()).unwrap_or_else(|e| full(&e));
                    cvals.push(format!("oor={oor}"));
                }
                let fk = if ct == ConflictType::SQLITE_CHANGESET_FOREIGN_KEY {
                    format!(" fk={:?}", item.fk_conflicts().map_err(|e| full(&e)))
                } else {
                    String::new()
                };
                clogs2.lock().unwrap().push(format!("{ct:?}:[{}]{fk}", cvals.join(",")));
                ConflictAction::SQLITE_CHANGESET_OMIT
            }));
            format!("app={r_app} logs={:?}", *clogs.lock().unwrap())
        }
        "sess_changeset_invert_and_concat" => {
            let c1 = memory()?;
            c1.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);")?;
            let mut s1 = Session::new(&c1)?;
            s1.attach(None::<&str>)?;
            c1.execute_batch("INSERT INTO t VALUES(1,10),(2,20);")?;
            let cs1 = s1.changeset()?;

            let mut s2 = Session::new(&c1)?;
            s2.attach(None::<&str>)?;
            c1.execute_batch("UPDATE t SET v=11 WHERE id=1; DELETE FROM t WHERE id=2; INSERT INTO t VALUES(3,30);")?;
            let cs2 = s2.changeset()?;

            let cat = Changeset::concat(&cs1, &cs2)?;
            let inv = cat.invert()?;

            let c2 = memory()?;
            c2.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);")?;
            c2.apply(&cat, None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT)?;
            let mid = c2.query_row("SELECT group_concat(id||':'||v, ',') FROM (SELECT id,v FROM t ORDER BY id)", [], |r| r.get::<_, String>(0))?;
            c2.apply(&inv, None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT)?;
            let end: i64 = int(&c2, "SELECT count(*) FROM t")?;
            format!("mid={mid} end={end} cat=[{}]", dump_changeset(&cat)?)
        }
        "sess_changegroup_add_and_output" => {
            let c1 = memory()?;
            c1.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);")?;
            let mut s1 = Session::new(&c1)?;
            s1.attach(None::<&str>)?;
            c1.execute_batch("INSERT INTO t VALUES(1,'a'),(2,'b');")?;
            let cs1 = s1.changeset()?;

            let mut s2 = Session::new(&c1)?;
            s2.attach(None::<&str>)?;
            c1.execute_batch("UPDATE t SET v='aa' WHERE id=1; DELETE FROM t WHERE id=2;")?;
            let cs2 = s2.changeset()?;

            let mut cg = Changegroup::new()?;
            cg.add(&cs1)?;
            cg.add(&cs2)?;
            let out = cg.output()?;
            format!("d=[{}]", dump_changeset(&out)?)
        }
        "sess_changeset_patchset_strm_tiny_chunks" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, s TEXT);")?;
            let mut s = Session::new(&c)?;
            s.attach(None::<&str>)?;
            c.execute_batch("WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM r WHERE i<30) INSERT INTO t SELECT i, printf('item_%03d', i) FROM r;")?;
            let cs = s.changeset()?;
            let ps = s.patchset()?;

            let mut w1 = ChunkedWriter::new(1);
            s.changeset_strm(&mut w1)?;
            let mut w2 = ChunkedWriter::new(3);
            s.patchset_strm(&mut w2)?;

            let eq_cs = dump_changeset(&cs)? == dump_changeset(&{
                let mut cg = Changegroup::new()?;
                cg.add_stream(&mut ChunkedReader::new(w1.buf.clone(), 2))?;
                cg.output()?
            })?;
            let eq_ps = dump_changeset(&ps)? == dump_changeset(&{
                let mut cg = Changegroup::new()?;
                cg.add_stream(&mut ChunkedReader::new(w2.buf.clone(), 2))?;
                cg.output()?
            })?;
            format!("cs_len_nonempty={} ps_len_nonempty={} eq_cs={eq_cs} eq_ps={eq_ps} w1={} w2={}", !w1.buf.is_empty(), !w2.buf.is_empty(), w1.buf.len(), w2.buf.len())
        }
        "sess_invert_concat_strm_tiny_chunks" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);")?;
            let mut s1 = Session::new(&c)?;
            s1.attach(None::<&str>)?;
            c.execute_batch("INSERT INTO t VALUES(1,'a'),(2,'b');")?;
            let mut buf1 = Vec::new();
            s1.changeset_strm(&mut buf1)?;

            let mut s2 = Session::new(&c)?;
            s2.attach(None::<&str>)?;
            c.execute_batch("UPDATE t SET v='aa' WHERE id=1; INSERT INTO t VALUES(3,'c');")?;
            let mut buf2 = Vec::new();
            s2.changeset_strm(&mut buf2)?;

            let mut cg1 = Changegroup::new()?;
            cg1.add_stream(&mut ChunkedReader::new(buf1, 1).with_interrupt(3))?;
            cg1.add_stream(&mut ChunkedReader::new(buf2, 2).with_interrupt(5))?;
            let mut cat_w = ChunkedWriter::new(1);
            cg1.output_strm(&mut cat_w)?;

            let mut cg_inv_in = Changegroup::new()?;
            cg_inv_in.add_stream(&mut ChunkedReader::new(cat_w.buf.clone(), 1).with_interrupt(4))?;
            let inv_cs = cg_inv_in.output()?.invert()?;
            let mut cg_inv_out = Changegroup::new()?;
            cg_inv_out.add(&inv_cs)?;
            let mut inv_w = ChunkedWriter::new(2);
            cg_inv_out.output_strm(&mut inv_w)?;

            let c2 = memory()?;
            c2.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);")?;
            c2.apply_strm(&mut ChunkedReader::new(cat_w.buf, 3), None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT)?;
            let mid = c2.query_row("SELECT group_concat(id||':'||v, ',') FROM (SELECT id,v FROM t ORDER BY id)", [], |r| r.get::<_, String>(0))?;
            c2.apply_strm(&mut ChunkedReader::new(inv_w.buf, 2), None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT)?;
            let end = int(&c2, "SELECT count(*) FROM t")?;
            format!("mid={mid} end={end}")
        }
        "sess_changegroup_strm_tiny_chunks" => {
            let (_c, cs, _ps) = setup_sample()?;
            let mut buf = Vec::new();
            // capture cs bytes via Changegroup::output_strm
            let mut cg0 = Changegroup::new()?;
            cg0.add(&cs)?;
            cg0.output_strm(&mut buf)?;

            let mut cg = Changegroup::new()?;
            cg.add_stream(&mut ChunkedReader::new(buf.clone(), 1).with_interrupt(2))?;
            let mut w = ChunkedWriter::new(1);
            cg.output_strm(&mut w)?;

            let mut cg_cmp = Changegroup::new()?;
            cg_cmp.add_stream(&mut ChunkedReader::new(w.buf.clone(), 7))?;
            let out = cg_cmp.output()?;
            format!("eq={} d=[{}]", dump_changeset(&out)? == dump_changeset(&cs)?, dump_changeset(&out)?)
        }
        "sess_apply_strm_chunks_and_filter" => {
            let c1 = memory()?;
            let schema = "CREATE TABLE a(id INTEGER PRIMARY KEY, v INT); CREATE TABLE b(id INTEGER PRIMARY KEY, v INT);";
            c1.execute_batch(schema)?;
            let mut s = Session::new(&c1)?;
            s.attach(None::<&str>)?;
            c1.execute_batch("INSERT INTO a VALUES(1,10),(2,20); INSERT INTO b VALUES(1,99);")?;
            let mut buf = Vec::new();
            s.changeset_strm(&mut buf)?;

            let c2 = memory()?;
            c2.execute_batch(schema)?;
            c2.apply_strm(
                &mut ChunkedReader::new(buf, 1).with_interrupt(4),
                Some(|t: &str| t == "a"),
                |_, _| ConflictAction::SQLITE_CHANGESET_ABORT,
            )?;
            let ca = int(&c2, "SELECT count(*) FROM a")?;
            let cb = int(&c2, "SELECT count(*) FROM b")?;
            format!("ca={ca} cb={cb}")
        }
        "sess_strm_io_errors" => {
            let (_c, cs, _) = setup_sample()?;
            let mut buf = Vec::new();
            let mut cg0 = Changegroup::new()?;
            cg0.add(&cs)?;
            cg0.output_strm(&mut buf)?;

            let c_err = memory()?;
            c_err.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b INT, c BLOB);")?;
            let mut s_err = Session::new(&c_err)?;
            s_err.attach(None::<&str>)?;
            c_err.execute("INSERT INTO t VALUES(1,'x',1,x'00')", [])?;

            let r1 = val(s_err.changeset_strm(&mut ChunkedWriter::new(1).with_fail(0)));
            let r2 = val(s_err.patchset_strm(&mut ChunkedWriter::new(1).with_fail(0)));
            let mut cg = Changegroup::new()?;
            let r3 = val(cg.add_stream(&mut ChunkedReader::new(buf.clone(), 2).with_fail(3)));
            cg.add_stream(&mut ChunkedReader::new(buf.clone(), 8))?;
            let r4 = val(cg.output_strm(&mut ChunkedWriter::new(1).with_fail(0)));
            let r5 = val(c_err.apply_strm(&mut ChunkedReader::new(buf, 2).with_fail(3), None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT));
            format!("r1={r1} r2={r2} r3={r3} r4={r4} r5={r5}")
        }
        "sess_apply_abort_rollback" => {
            let c1 = memory()?;
            c1.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v INT);")?;
            let mut s = Session::new(&c1)?;
            s.attach(None::<&str>)?;
            c1.execute_batch("INSERT INTO t VALUES(1,10),(2,20);")?;
            let cs = s.changeset()?;

            let c2 = memory()?;
            c2.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v INT); INSERT INTO t VALUES(2,99);")?;
            let r = val(c2.apply(&cs, None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT));
            let cnt = int(&c2, "SELECT count(*) FROM t")?;
            format!("r={r} cnt={cnt}")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
