use rusqlite::{config::DbConfig, Connection};
use std::{collections::BTreeMap, io::Write, time::Instant};

fn open() -> Connection {
    let c = Connection::open("a.db").unwrap();
    c.execute_batch("PRAGMA secure_delete=on; PRAGMA soft_heap_limit=8388608; PRAGMA foreign_keys=on;").unwrap();
    c.pragma_update(None, "temp_store", "memory").unwrap();
    c.pragma_update(None, "auto_vacuum", "INCREMENTAL").unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.pragma_update(None, "synchronous", "NORMAL").unwrap();
    c.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DML, false).unwrap();
    c.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DDL, false).unwrap();
    c
}

fn main() {
    let mut best: BTreeMap<String, f64> = BTreeMap::new();
    for _ in 0..9 {
        for s in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("a.db{s}"));
        }
        let mut note = |what: &str, t: Instant| {
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let b = best.entry(what.to_string()).or_insert(f64::MAX);
            *b = b.min(ms);
        };
        let all = Instant::now();
        let t = Instant::now();
        let mut conns = vec![open(), open(), open()];
        note("1 open 3 connections", t);
        conns[0].execute_batch("CREATE TABLE config(id INTEGER PRIMARY KEY, keyname TEXT, value TEXT); CREATE INDEX config_i ON config(keyname); INSERT INTO config(keyname, value) VALUES('version', '0')").unwrap();
        let mut version = 0;
        let mut phase = |what: &str, n: usize, sql: &dyn Fn(usize) -> String| {
            let t = Instant::now();
            for i in 0..n {
                version += 1;
                let tx = conns[0].transaction().unwrap();
                let _: String = tx.query_row("SELECT IFNULL(value, ?) FROM config WHERE keyname=?", ("0", "version"), |r| r.get(0)).unwrap();
                tx.execute("UPDATE config SET value=? WHERE keyname=?", (version.to_string(), "version")).unwrap();
                tx.execute_batch(&sql(i)).unwrap();
                tx.commit().unwrap();
            }
            note(what, t);
        };
        phase("2 create 60 tables", 60, &|i| format!("CREATE TABLE t{i}(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT DEFAULT '', addr TEXT DEFAULT '' COLLATE NOCASE, origin INTEGER DEFAULT 0, blocked INTEGER DEFAULT 0, last_seen INTEGER DEFAULT 0, param TEXT DEFAULT '', UNIQUE(name, addr)) STRICT"));
        phase("3 create 47 indexes", 47, &|i| format!("CREATE INDEX i{i} ON t{i}(name, addr)"));
        phase("4 add 56 columns", 56, &|i| format!("ALTER TABLE t{} ADD COLUMN c{i} INTEGER DEFAULT 0", i % 20));
        phase("5 rename 13 tables", 13, &|i| format!("ALTER TABLE t{i} RENAME TO r{i}"));
        phase("6 drop 13 tables", 13, &|i| format!("DROP TABLE r{i}"));
        phase("7 33 updates", 33, &|i| format!("UPDATE t{} SET origin=1", 20 + i));
        drop(conns);
        note("8 all", all);
    }
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open("/tmp/speed.txt").unwrap();
    for (k, v) in best {
        writeln!(f, "{} {k}: {v:.1} ms", std::env::current_dir().unwrap().display()).unwrap();
    }
}
