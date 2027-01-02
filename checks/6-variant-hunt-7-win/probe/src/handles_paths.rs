use crate::{did, empty, io, list, sql, why};
use rusqlite::{Connection, OpenFlags, backup::Backup};
use std::{
    fs,
    io::{BufRead, BufReader, Write, stdin},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

pub struct Other {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
}

impl Other {
    pub fn start(exe: &str, file: &Path) -> Other {
        let mut child = Command::new(exe)
            .arg("serve")
            .arg(file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let to = child.stdin.take();
        let from = BufReader::new(child.stdout.take().unwrap());
        Other { child, to, from }
    }
    pub fn tell(&mut self, line: &str) {
        let _ = writeln!(self.to.as_mut().unwrap(), "{line}");
    }
    pub fn answer(&mut self) -> String {
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        if line.is_empty() { "WRONG: process ended".into() } else { line.trim_end().into() }
    }
    pub fn ask(&mut self, line: &str) -> String {
        self.tell(line);
        self.answer()
    }
    pub fn must(&mut self, line: &str) {
        assert_eq!(self.ask(line), "ok", "{line}");
    }
    pub fn end(mut self) {
        self.to = None;
        self.child.wait().unwrap();
    }
    pub fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

pub fn serve(file: &str) {
    let shared = format!("file:{}?vfs=unix", file.replace('\\', "/"));
    let c = match Connection::open(if cfg!(feature = "unix") { &shared } else { file }) {
        Ok(c) => c,
        Err(e) => {
            let answer = format!("open: {}", why(e));
            return stdin().lines().for_each(|_| println!("{answer}"));
        }
    };
    c.busy_timeout(Duration::from_secs(2)).unwrap();
    for line in stdin().lines() {
        let line = line.unwrap();
        let answer = match line.split_once(' ') {
            Some(("timeout", ms)) => did(c.busy_timeout(Duration::from_millis(ms.parse().unwrap()))),
            _ => sql(&c, &line),
        };
        println!("{answer}");
    }
}

fn check_rm_ren(p: &Path, away: &Path) -> String {
    let ren = io(fs::rename(p, away));
    if ren == "ok" {
        let _ = fs::rename(away, p);
    }
    let rm = io(fs::remove_file(p));
    format!("ren={ren},rm={rm}")
}

pub fn run(case: &str, dir: &Path, writer: &str, reader: &str) -> bool {
    match case {
        "leak_close_all_modes" => leak_close_all_modes(dir),
        "leak_detach_all_modes" => leak_detach_all_modes(dir),
        "leak_vacuum_and_vacuum_into" => leak_vacuum_and_vacuum_into(dir),
        "leak_backup_done_and_aborted" => leak_backup_done_and_aborted(dir),
        "leak_failed_opens" => leak_failed_opens(dir),
        "leak_journal_mode_cycle" => leak_journal_mode_cycle(dir),
        "leak_locking_mode_exclusive" => leak_locking_mode_exclusive(dir),
        "open_literal_suffix_names" => open_literal_suffix_names(dir),
        "two_conn_same_proc_modes" => two_conn_same_proc_modes(dir),
        "two_conn_wal_to_delete" => two_conn_wal_to_delete(dir),
        "two_proc_delete_turns" => two_proc_delete_turns(dir, writer, reader),
        "two_proc_wal_concurrent" => two_proc_wal_concurrent(dir, writer, reader),
        "two_proc_shared_delete" => two_proc_shared_delete(dir, writer, reader),
        "two_proc_shared_wal_to_delete" => two_proc_shared_wal_to_delete(dir, writer, reader),
        "paths_main_variants" => paths_main_variants(dir),
        "paths_uri_and_extended" => paths_uri_and_extended(dir),
        "paths_attach_variants" => paths_attach_variants(dir),
        "paths_drive_and_root_relative" => paths_drive_and_root_relative(dir),
        "paths_unicode_and_long" => paths_unicode_and_long(dir),
        "paths_cwd_differs_from_db" => paths_cwd_differs_from_db(dir),
        "paths_same_file_different_spellings" => paths_same_file_different_spellings(dir),
        "readonly_attr_and_temp_store_file" => readonly_attr_and_temp_store_file(dir),
        "two_conn_wal_threads" => two_conn_wal_threads(dir),
        "same_proc_wal_backup_concurrent" => same_proc_wal_backup_concurrent(dir),
        "many_conns_36_and_large_sort" => many_conns_36_and_large_sort(dir),
        "large_utf16_and_query_win" => large_utf16_and_query_win(dir),
        _ => return false,
    }
    true
}

fn leak_close_all_modes(dir: &Path) {
    for mode in ["DELETE", "TRUNCATE", "PERSIST", "WAL", "MEMORY", "OFF"] {
        empty(dir);
        let db = dir.join("a.db");
        let away = dir.join("away.db");
        let c = Connection::open(&db).unwrap();
        c.execute_batch(&format!(
            "PRAGMA journal_mode={mode}; CREATE TABLE t(x INT); INSERT INTO t VALUES (1);
             BEGIN; INSERT INTO t VALUES (2); ROLLBACK;
             INSERT INTO t VALUES (3);"
        ))
        .unwrap();
        let while_open = check_rm_ren(&db, &away);
        let close_r = did(c.close().map_err(|(_, e)| e));
        let after_db = check_rm_ren(&db, &away);
        let files_left = list(dir);
        // Try deleting any leftover sidecar (-journal in TRUNCATE/PERSIST)
        let mut side_rm = Vec::new();
        for sfx in ["-journal", "-wal", "-shm"] {
            let p = Path::new(&format!("{}{sfx}", db.display())).to_path_buf();
            if p.exists() {
                side_rm.push(format!("{sfx}:{}", io(fs::remove_file(&p))));
            }
        }
        println!("{mode}: open=({while_open}) close={close_r} after=({after_db}) side=[{}] left=[{files_left}]", side_rm.join(","));
    }
}

fn leak_detach_all_modes(dir: &Path) {
    for mode in ["DELETE", "TRUNCATE", "PERSIST", "WAL"] {
        empty(dir);
        let main_db = dir.join("m.db");
        let aux_db = dir.join("b_aux.db");
        let away = dir.join("away.db");
        let c = Connection::open(&main_db).unwrap();
        c.execute("ATTACH ?1 AS aux", [aux_db.to_str().unwrap()]).unwrap();
        c.execute_batch(&format!(
            "PRAGMA main.journal_mode={mode}; PRAGMA aux.journal_mode={mode};
             CREATE TABLE main.t(x); CREATE TABLE aux.u(x);
             BEGIN; INSERT INTO main.t VALUES (1); INSERT INTO aux.u VALUES (1); COMMIT;"
        ))
        .unwrap();
        let before_det = check_rm_ren(&aux_db, &away);
        let det = sql(&c, "DETACH DATABASE aux");
        let after_det = check_rm_ren(&aux_db, &away);
        let main_still = sql(&c, "SELECT count(*) FROM main.t");
        println!("{mode}: before=({before_det}) det={det} after=({after_det}) main={main_still}");
    }
}

fn leak_vacuum_and_vacuum_into(dir: &Path) {
    let a = dir.join("a.db");
    let b = dir.join("b.db");
    let away = dir.join("away.db");
    let c = Connection::open(&a).unwrap();
    c.execute_batch(
        "CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
         WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<500)
         INSERT INTO t SELECT i, zeroblob(500) FROM n;
         DELETE FROM t WHERE id % 2 = 0;",
    )
    .unwrap();
    println!("vacuum: {}", sql(&c, "VACUUM"));
    println!("vacuum_into: {}", did(c.execute("VACUUM INTO ?1", [b.to_str().unwrap()])));
    // Delete & rename b.db IMMEDIATELY while main stays open!
    println!("b_while_a_open: {}", check_rm_ren(&b, &away));
    println!("a_still_open: {}", sql(&c, "SELECT count(*) FROM t"));
    drop(c);
    println!("a_after_close: {}", check_rm_ren(&a, &away));
}

fn leak_backup_done_and_aborted(dir: &Path) {
    let src_p = dir.join("src.db");
    let dst_p = dir.join("dst.db");
    let dst2_p = dir.join("dst2.db");
    let away = dir.join("away.db");
    let src = Connection::open(&src_p).unwrap();
    src.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
         WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<800)
         INSERT INTO t SELECT i, zeroblob(800) FROM n;",
    )
    .unwrap();

    // Case 1: complete backup, drop dst while src stays open
    {
        let mut dst = Connection::open(&dst_p).unwrap();
        let bk = Backup::new(&src, &mut dst).unwrap();
        println!("done_run: {}", did(bk.run_to_completion(50, Duration::ZERO, None)));
    }
    println!("done_dst: {}", check_rm_ren(&dst_p, &away));

    // Case 2: aborted mid-backup, drop Backup & dst while src stays open
    {
        let mut dst2 = Connection::open(&dst2_p).unwrap();
        let bk = Backup::new(&src, &mut dst2).unwrap();
        println!("mid_step: {:?}", bk.step(3).is_ok());
        drop(bk);
    }
    println!("mid_dst2: {}", check_rm_ren(&dst2_p, &away));
    println!("src_ok: {}", sql(&src, "SELECT count(*) FROM t"));
    drop(src);
    println!("src_after: {}", check_rm_ren(&src_p, &away));
}

fn leak_failed_opens(dir: &Path) {
    let bad = dir.join("bad.db");
    let away = dir.join("away.db");
    fs::write(&bad, b"not a sqlite database header at all 1234567890").unwrap();
    let r1 = match Connection::open(&bad) {
        Ok(c) => sql(&c, "SELECT * FROM sqlite_schema"),
        Err(e) => why(e),
    };
    let after_bad = check_rm_ren(&bad, &away);

    let miss = dir.join("missing.db");
    let r2 = did(Connection::open_with_flags(&miss, OpenFlags::SQLITE_OPEN_READ_ONLY));
    let r3 = did(Connection::open(dir));
    println!("bad={r1} bad_rm=({after_bad}) miss_ro={r2} dir_open={r3}");
}

fn leak_journal_mode_cycle(dir: &Path) {
    let db = dir.join("cyc.db");
    let away = dir.join("away.db");
    let c = Connection::open(&db).unwrap();
    c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);").unwrap();
    let mut seq = Vec::new();
    for m in ["WAL", "DELETE", "TRUNCATE", "PERSIST", "MEMORY", "OFF", "WAL", "DELETE"] {
        let jm = sql(&c, &format!("PRAGMA journal_mode={m}"));
        let ins = sql(&c, "INSERT INTO t VALUES (2)");
        seq.push(format!("{m}:{jm}:{ins}"));
    }
    let cnt = sql(&c, "SELECT count(*) FROM t");
    drop(c);
    println!("seq=[{}] cnt={cnt} rm=({})", seq.join(","), check_rm_ren(&db, &away));
}

fn leak_locking_mode_exclusive(dir: &Path) {
    for mode in ["DELETE", "WAL"] {
        empty(dir);
        let db = dir.join("ex.db");
        let away = dir.join("away.db");
        let c = Connection::open(&db).unwrap();
        c.execute_batch(&format!(
            "PRAGMA locking_mode=EXCLUSIVE; PRAGMA journal_mode={mode};
             CREATE TABLE t(x INT); INSERT INTO t VALUES (1);"
        ))
        .unwrap();
        let while_open = check_rm_ren(&db, &away);
        drop(c);
        let after = check_rm_ren(&db, &away);
        println!("{mode}: open=({while_open}) after=({after})");
    }
}

fn open_literal_suffix_names(dir: &Path) {
    for name in ["app-wal", "app-journal", "app-shm"] {
        empty(dir);
        let db = dir.join(name);
        let away = dir.join("away");
        let c = Connection::open(&db).unwrap();
        c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES (1);").unwrap();
        let ren = io(fs::rename(&db, &away));
        let rm = io(fs::remove_file(&db));
        println!("{name}: ren={ren} rm={rm}");
    }
}

fn two_conn_same_proc_modes(dir: &Path) {
    for mode in ["DELETE", "TRUNCATE", "PERSIST", "WAL"] {
        empty(dir);
        let db = dir.join("tc.db");
        let c1 = Connection::open(&db).unwrap();
        c1.execute_batch(&format!("PRAGMA journal_mode={mode}; CREATE TABLE t(x INT); INSERT INTO t VALUES (1);")).unwrap();
        let c2 = Connection::open(&db).unwrap();
        c1.busy_timeout(Duration::from_millis(200)).unwrap();
        c2.busy_timeout(Duration::from_millis(200)).unwrap();
        let b1 = sql(&c1, "BEGIN IMMEDIATE");
        let i1 = sql(&c1, "INSERT INTO t VALUES (2)");
        let i2_busy = sql(&c2, "INSERT INTO t VALUES (3)");
        let cm1 = sql(&c1, "COMMIT");
        let i2_ok = sql(&c2, "INSERT INTO t VALUES (4)");
        let rb = did(c2.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (5); ROLLBACK"));
        let ck = if mode == "WAL" { sql(&c1, "PRAGMA wal_checkpoint(TRUNCATE)") } else { "na".into() };
        let cnt = sql(&c2, "SELECT group_concat(x) FROM t");
        println!("{mode}: b1={b1} i1={i1} i2b={i2_busy} cm1={cm1} i2ok={i2_ok} rb={rb} ck={ck} cnt={cnt}");
    }
}

fn two_conn_wal_to_delete(dir: &Path) {
    let db = dir.join("wd.db");
    let c1 = Connection::open(&db).unwrap();
    c1.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x INT); INSERT INTO t VALUES (1);").unwrap();
    let c2 = Connection::open(&db).unwrap();
    let r_c2 = sql(&c2, "SELECT count(*) FROM t");
    let sw = sql(&c1, "PRAGMA journal_mode=DELETE");
    let w_c2 = sql(&c2, "INSERT INTO t VALUES (2)");
    let cnt = sql(&c1, "SELECT group_concat(x) FROM t");
    drop((c1, c2));
    let away = dir.join("away.db");
    println!("r_c2={r_c2} sw={sw} w_c2={w_c2} cnt={cnt} after=({})", check_rm_ren(&db, &away));
}

fn two_proc_delete_turns(dir: &Path, writer: &str, reader: &str) {
    let db = dir.join("tp.db");
    for mode in ["DELETE", "TRUNCATE", "PERSIST"] {
        empty(dir);
        let mut w = Other::start(writer, &db);
        let jm = w.ask(&format!("PRAGMA journal_mode={mode}"));
        w.must("CREATE TABLE t(x INT)");
        w.must("INSERT INTO t VALUES (1)");
        w.end();
        let mut r = Other::start(reader, &db);
        let q1 = r.ask("SELECT count(*) FROM t");
        let i1 = r.ask("INSERT INTO t VALUES (2)");
        r.end();
        let mut w2 = Other::start(writer, &db);
        let q2 = w2.ask("SELECT group_concat(x) FROM t");
        w2.end();
        println!("{mode}: jm={jm} q1={q1} i1={i1} q2={q2}");
    }
}

fn two_proc_wal_concurrent(dir: &Path, writer: &str, reader: &str) {
    let db = dir.join("tpw.db");
    let mut w = Other::start(writer, &db);
    println!("jm={} ct={} ins={}", w.ask("PRAGMA journal_mode=WAL"), w.ask("CREATE TABLE t(x INT)"), w.ask("INSERT INTO t VALUES (1)"));
    let mut r = Other::start(reader, &db);
    println!("r_cnt={} r_ins={} ck={} w_cnt={}", r.ask("SELECT count(*) FROM t"), r.ask("INSERT INTO t VALUES (2)"), w.ask("PRAGMA wal_checkpoint(TRUNCATE)"), w.ask("SELECT count(*) FROM t"));
    r.end();
    w.end();
}

fn two_proc_shared_delete(dir: &Path, writer: &str, reader: &str) {
    let db = dir.join("tsd.db");
    let mut w = Other::start(writer, &db);
    w.must("CREATE TABLE t(x INT)");
    w.must("INSERT INTO t VALUES (1)");
    let mut r = Other::start(reader, &db);
    let r1 = r.ask("SELECT count(*) FROM t");
    let w1 = w.ask("BEGIN IMMEDIATE");
    let w2 = w.ask("INSERT INTO t VALUES (2)");
    let r_busy = r.ask("INSERT INTO t VALUES (3)");
    let cm = w.ask("COMMIT");
    let r2 = r.ask("INSERT INTO t VALUES (4)");
    let rb = r.ask("BEGIN IMMEDIATE; INSERT INTO t VALUES (5); ROLLBACK");
    let both = format!("{}|{}", w.ask("SELECT group_concat(x) FROM t"), r.ask("SELECT group_concat(x) FROM t"));
    r.end();
    w.end();
    println!("r1={r1} w1={w1} w2={w2} r_busy={r_busy} cm={cm} r2={r2} rb={rb} both={both}");
}

fn two_proc_shared_wal_to_delete(dir: &Path, writer: &str, reader: &str) {
    let db = dir.join("tsw.db");
    let mut w = Other::start(writer, &db);
    let jm = w.ask("PRAGMA journal_mode=WAL");
    w.must("CREATE TABLE t(x INT)");
    w.must("INSERT INTO t VALUES (1)");
    let mut r = Other::start(reader, &db);
    let rq = r.ask("SELECT count(*) FROM t");
    let sw = w.ask("PRAGMA journal_mode=DELETE");
    let rw = r.ask("INSERT INTO t VALUES (2)");
    let wq = w.ask("SELECT group_concat(x) FROM t");
    r.end();
    w.end();
    println!("jm={jm} rq={rq} sw={sw} rw={rw} wq={wq}");
}

fn report_conn(label: &str, c: &Connection) {
    let p = c.path().map(|s| s.to_owned());
    let p_ok = p.as_deref().map(|s| io(fs::metadata(s)));
    let dl = sql(c, "PRAGMA database_list");
    let mut dl_meta = Vec::new();
    for row in dl.split(", ") {
        let f = row.rsplit('|').next().unwrap_or("");
        if !f.is_empty() {
            dl_meta.push(io(fs::metadata(f)));
        }
    }
    println!("{label}: path={p:?} p_meta={p_ok:?} dl=[{dl}] dl_meta=[{}]", dl_meta.join(","));
}

fn paths_main_variants(dir: &Path) {
    fs::create_dir_all(dir.join("sub")).unwrap();
    let d_str = dir.to_str().unwrap();
    std::env::set_current_dir(dir).unwrap();
    let cases = [
        ("abs_bs", format!(r"{d_str}\a.db")),
        ("abs_fs", format!("{}/a.db", d_str.replace('\\', "/"))),
        ("lower_c", format!("c:{}\\a.db", d_str.strip_prefix("C:").unwrap_or(d_str))),
        ("dot_dot", format!(r"{d_str}\sub\..\a.db")),
        ("rel_plain", "rel.db".to_owned()),
        ("rel_dot", r".\reldot.db".to_owned()),
        ("rel_sub_dotdot", r"sub\..\reldd.db".to_owned()),
    ];
    for (label, p) in cases {
        match Connection::open(&p) {
            Ok(c) => {
                c.execute_batch("CREATE TABLE IF NOT EXISTS t(x); INSERT INTO t VALUES (1);").unwrap();
                report_conn(label, &c);
            }
            Err(e) => println!("{label}: err={}", why(e)),
        }
    }
    std::env::set_current_dir("C:\\").unwrap();
}

fn paths_uri_and_extended(dir: &Path) {
    let d_fwd = dir.to_str().unwrap().replace('\\', "/");
    let d_bs = dir.to_str().unwrap();
    std::env::set_current_dir(dir).unwrap();
    let cases = [
        ("uri_3slash", format!("file:///{d_fwd}/u1.db")),
        ("uri_1slash", format!("file:/{d_fwd}/u2.db")),
        ("uri_noslash", format!("file:{d_fwd}/u3.db?mode=rwc")),
        ("uri_rel", "file:urel.db?mode=rwc".to_owned()),
        ("uri_pct", format!("file:///{d_fwd}/my%20db.db")),
        ("ext_prefix", format!(r"\\?\{d_bs}\ext.db")),
    ];
    for (label, p) in cases {
        match Connection::open(&p) {
            Ok(c) => {
                c.execute_batch("CREATE TABLE IF NOT EXISTS t(x); INSERT INTO t VALUES (1);").unwrap();
                report_conn(label, &c);
            }
            Err(e) => println!("{label}: err={}", why(e)),
        }
    }
    std::env::set_current_dir("C:\\").unwrap();
}

fn paths_attach_variants(dir: &Path) {
    fs::create_dir_all(dir.join("sub")).unwrap();
    let d_bs = dir.to_str().unwrap();
    let d_fwd = d_bs.replace('\\', "/");
    std::env::set_current_dir(dir).unwrap();
    let c = Connection::open(dir.join("m.db")).unwrap();
    c.execute_batch("CREATE TABLE t(x);").unwrap();
    let attaches = [
        ("att_rel", "b1.db".to_owned()),
        ("att_dot", r".\b2.db".to_owned()),
        ("att_dotdot", r"sub\..\b3.db".to_owned()),
        ("att_fwd", format!("{d_fwd}/b4.db")),
        ("att_uri3", format!("file:///{d_fwd}/b5.db")),
        ("att_ext", format!(r"\\?\{d_bs}\b6.db")),
    ];
    for (label, p) in attaches {
        let ar = did(c.execute("ATTACH ?1 AS ax", [&p]));
        let cr = did(c.execute_batch("CREATE TABLE ax.u(x); INSERT INTO ax.u VALUES (1)"));
        report_conn(label, &c);
        let dr = sql(&c, "DETACH ax");
        println!("{label}_ops: att={ar} cr={cr} det={dr}");
    }
    std::env::set_current_dir("C:\\").unwrap();
}

fn paths_drive_and_root_relative(dir: &Path) {
    let rest = dir.to_str().unwrap().strip_prefix("C:\\").unwrap();
    std::env::set_current_dir(dir).unwrap();
    let c = Connection::open(dir.join("m.db")).unwrap();
    for (label, p) in [
        ("root_rel", format!(r"\{rest}\rr.db")),
        ("drive_rel", "C:dr.db".to_owned()),
    ] {
        let open_r = match Connection::open(&p) {
            Ok(c2) => {
                let w = did(c2.execute_batch("CREATE TABLE IF NOT EXISTS t(x); INSERT INTO t VALUES (1);"));
                report_conn(&format!("{label}_open"), &c2);
                w
            }
            Err(e) => why(e),
        };
        let att_r = did(c.execute("ATTACH ?1 AS ax", [&p]));
        report_conn(&format!("{label}_att"), &c);
        let _ = c.execute_batch("DETACH ax");
        println!("{label}: open_w={open_r} att={att_r}");
    }
    std::env::set_current_dir("C:\\").unwrap();
}

fn paths_unicode_and_long(dir: &Path) {
    let udir = dir.join("日本語");
    fs::create_dir_all(&udir).unwrap();
    let ufile = udir.join("ﾃｽﾄ.db");
    let c = Connection::open(&ufile).unwrap();
    c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x); INSERT INTO t VALUES (1);").unwrap();
    report_conn("unicode", &c);
    drop(c);

    // ~245-char ASCII path AND >260-char extended \\?\ path
    let mut long_dir = dir.to_path_buf();
    for _ in 0..3 {
        long_dir = long_dir.join("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    }
    fs::create_dir_all(&long_dir).unwrap();
    let lfile = long_dir.join("b.db");
    let r = match Connection::open(&lfile) {
        Ok(c2) => {
            let w = did(c2.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x); INSERT INTO t VALUES (1);"));
            report_conn("long245", &c2);
            w
        }
        Err(e) => why(e),
    };
    let ext_long_dir = long_dir.join("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    fs::create_dir_all(format!(r"\\?\{}", ext_long_dir.display())).unwrap();
    let ext_long_file = format!(r"\\?\{}\c.db", ext_long_dir.display());
    let r_ext = match Connection::open(&ext_long_file) {
        Ok(c3) => {
            let w = did(c3.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x); INSERT INTO t VALUES (1);"));
            report_conn("long_ext290", &c3);
            w
        }
        Err(e) => why(e),
    };
    println!("long_w={r} ext_long_w={r_ext}");
    let _ = fs::remove_dir_all(format!(r"\\?\{}", dir.display()));
}

fn paths_cwd_differs_from_db(dir: &Path) {
    // Set current directory to C:\Windows (read-only for non-admin or different drive/folder!)
    std::env::set_current_dir(r"C:\Windows").unwrap();
    let a = dir.join("a.db");
    let b = dir.join("b.db");
    let c = Connection::open(&a).unwrap();
    c.execute("ATTACH ?1 AS b", [b.to_str().unwrap()]).unwrap();
    let r1 = did(c.execute_batch(
        "PRAGMA main.journal_mode=WAL; PRAGMA b.journal_mode=WAL;
         CREATE TABLE main.t(x); CREATE TABLE b.u(x);
         BEGIN; INSERT INTO main.t VALUES (1); INSERT INTO b.u VALUES (2); COMMIT;",
    ));
    let r2 = did(c.execute_batch("PRAGMA main.journal_mode=DELETE; PRAGMA b.journal_mode=DELETE; VACUUM;"));
    report_conn("cwd_win", &c);
    std::env::set_current_dir("C:\\").unwrap();
    println!("r1={r1} r2={r2}");
}

fn paths_same_file_different_spellings(dir: &Path) {
    std::env::set_current_dir(dir).unwrap();
    let d_str = dir.to_str().unwrap();
    let p1 = format!(r"{d_str}\same.db");
    let p2 = format!("c:{}/same.db", d_str.strip_prefix("C:").unwrap().replace('\\', "/"));
    let p3 = "same.db".to_owned();
    let c1 = Connection::open(&p1).unwrap();
    c1.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x INT); INSERT INTO t VALUES (1);").unwrap();
    let c2 = Connection::open(&p2).unwrap();
    let c3 = Connection::open(&p3).unwrap();
    let w2 = sql(&c2, "INSERT INTO t VALUES (2)");
    let q3 = sql(&c3, "SELECT group_concat(x) FROM t");
    std::env::set_current_dir("C:\\").unwrap();
    println!("w2={w2} q3={q3}");
}

fn readonly_attr_and_temp_store_file(dir: &Path) {
    let db = dir.join("ro.db");
    {
        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);
             WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<600)
             INSERT INTO t SELECT i, hex(zeroblob(400)) FROM n;",
        )
        .unwrap();
        c.execute_batch("PRAGMA temp_store=FILE; PRAGMA cache_size=5;").unwrap();
        let s = sql(
            &c,
            "SELECT count(*), min(length(v)) FROM (SELECT * FROM t ORDER BY v DESC, id DESC);",
        );
        println!("sort={s}");
    }
    let mut perms = fs::metadata(&db).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&db, perms).unwrap();

    let r_def = match Connection::open(&db) {
        Ok(c) => format!("q={},w={}", sql(&c, "SELECT count(*) FROM t"), sql(&c, "INSERT INTO t VALUES (9999, 'x')")),
        Err(e) => why(e),
    };
    let r_ro = match Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(c) => format!("q={},w={}", sql(&c, "SELECT count(*) FROM t"), sql(&c, "INSERT INTO t VALUES (9999, 'x')")),
        Err(e) => why(e),
    };
    println!("def=({r_def}) ro=({r_ro})");
}

fn two_conn_wal_threads(dir: &Path) {
    let db = dir.join("wth.db");
    let c1 = Connection::open(&db).unwrap();
    c1.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x INT); INSERT INTO t VALUES (0);").unwrap();
    c1.busy_timeout(Duration::from_millis(2000)).unwrap();
    let c2 = Connection::open(&db).unwrap();
    c2.busy_timeout(Duration::from_millis(2000)).unwrap();

    let h1 = std::thread::spawn(move || {
        for i in 1..=20 {
            c1.execute("INSERT INTO t VALUES (?1)", [i]).unwrap();
        }
        sql(&c1, "SELECT count(*) FROM t")
    });
    let h2 = std::thread::spawn(move || {
        let mut last = String::new();
        for _ in 0..20 {
            last = sql(&c2, "SELECT count(*) >= 1 FROM t");
        }
        (c2, last)
    });
    let cnt1 = h1.join().unwrap();
    let (c2, ok2) = h2.join().unwrap();
    println!("cnt1={cnt1} ok2={ok2} fin={} ic={}", sql(&c2, "SELECT count(*), sum(x) FROM t"), sql(&c2, "PRAGMA integrity_check"));
}

fn same_proc_wal_backup_concurrent(dir: &Path) {
    let src_p = dir.join("bsrc.db");
    let dst_p = dir.join("bdst.db");
    let src = Connection::open(&src_p).unwrap();
    src.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
         WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<200)
         INSERT INTO t SELECT i, zeroblob(1500) FROM n;",
    )
    .unwrap();
    let w = Connection::open(&src_p).unwrap();
    w.busy_timeout(Duration::from_millis(2000)).unwrap();
    let mut dst = Connection::open(&dst_p).unwrap();
    let bk = Backup::new(&src, &mut dst).unwrap();
    let s1 = did(bk.step(3));
    w.execute("INSERT INTO t VALUES (901, zeroblob(1500))", []).unwrap();
    let s2 = did(bk.step(3));
    w.execute("INSERT INTO t VALUES (902, zeroblob(1500))", []).unwrap();
    let rest = did(bk.run_to_completion(5, Duration::from_millis(2), None));
    drop(bk);
    println!(
        "s1={s1} s2={s2} rest={rest} dst={} src={} ic={}",
        sql(&dst, "SELECT count(*) FROM t"),
        sql(&w, "SELECT count(*) FROM t"),
        sql(&dst, "PRAGMA integrity_check")
    );
}

fn many_conns_36_and_large_sort(dir: &Path) {
    let db = dir.join("m36.db");
    let mut conns = Vec::with_capacity(36);
    for _ in 0..36 {
        let c = Connection::open(&db).unwrap();
        c.busy_timeout(Duration::from_millis(2000)).unwrap();
        conns.push(c);
    }
    conns[0]
        .execute_batch(
            "CREATE TABLE t(id INTEGER PRIMARY KEY, v BLOB);
             WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<200)
             INSERT INTO t SELECT i, zeroblob(100000) FROM n;",
        )
        .unwrap();
    let w31 = sql(&conns[31], "INSERT INTO t VALUES (901, zeroblob(1000))");
    let w35 = sql(&conns[35], "INSERT INTO t VALUES (902, zeroblob(1000))");
    let sort35 = sql(&conns[35], "SELECT count(*), max(length(v)) FROM (SELECT v FROM t ORDER BY v DESC, id DESC)");
    let cnt0 = sql(&conns[0], "SELECT count(*) FROM t");
    let ic = sql(&conns[0], "PRAGMA integrity_check");
    println!("w31={w31} w35={w35} sort35={sort35} cnt0={cnt0} ic={ic}");
}

fn large_utf16_and_query_win(dir: &Path) {
    let db = dir.join("u16.db");
    let c = Connection::open(&db).unwrap();
    c.execute_batch("PRAGMA encoding='UTF-16le'; CREATE TABLE t(x TEXT, b BLOB);")
        .unwrap();
    let w = sql(&c, "INSERT INTO t VALUES (hex(zeroblob(10000000)), zeroblob(10000000))");
    let s_len = match c.query_row("SELECT x FROM t", [], |r| r.get::<_, String>(0)) {
        Ok(s) => format!("ok({})", s.len()),
        Err(e) => why(e),
    };
    let b_len = match c.query_row("SELECT b FROM t", [], |r| r.get::<_, Vec<u8>>(0)) {
        Ok(b) => format!("ok({})", b.len()),
        Err(e) => why(e),
    };
    println!("w={w} s={s_len} b={b_len}");
}
