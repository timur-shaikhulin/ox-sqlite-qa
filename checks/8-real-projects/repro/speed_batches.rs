use rusqlite::{params, Connection};
use std::{collections::BTreeMap, io::Write, time::Instant};

const N: usize = 512;

fn run(name: &str, pragmas: &str, one_group: bool, best: &mut BTreeMap<String, f64>) {
    for f in ["a.db", "a.db-wal", "a.db-shm", "a.db-journal"] {
        let _ = std::fs::remove_file(f);
    }
    let mut db = Connection::open("a.db").unwrap();
    db.execute_batch(pragmas).unwrap();
    db.execute_batch(
        "CREATE TABLE item(e INTEGER NOT NULL, grp TEXT NOT NULL, id TEXT NOT NULL, label TEXT NOT NULL, t0 INTEGER NOT NULL, t1 INTEGER NOT NULL, body TEXT NOT NULL, size INTEGER NOT NULL, PRIMARY KEY(e, grp, id));
         CREATE INDEX item_g ON item(e, grp); CREATE INDEX item_t ON item(e, t0, grp);
         CREATE TABLE attr(e INTEGER NOT NULL, grp TEXT NOT NULL, id TEXT NOT NULL, n INTEGER NOT NULL, k TEXT NOT NULL, v TEXT NOT NULL, PRIMARY KEY(e, grp, id, n));
         CREATE INDEX attr_k ON attr(e, k, v, grp);
         CREATE TABLE total(e INTEGER NOT NULL, grp TEXT NOT NULL, seen INTEGER NOT NULL, items INTEGER NOT NULL, size INTEGER NOT NULL, image INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(e, grp));
         CREATE INDEX total_s ON total(e, seen, grp);",
    )
    .unwrap();
    let body = "b".repeat(420);
    let mut sums: BTreeMap<(&str, &str), f64> = BTreeMap::new();
    for batch in 0..96usize {
        let part = if batch < 16 { "batches 1-16" } else if batch >= 80 { "batches 81-96" } else { "between" };
        let mut t = Instant::now();
        let mut note = |what: &'static str, t: &mut Instant| {
            *sums.entry((part, what)).or_default() += t.elapsed().as_secs_f64() * 1000.0 / 16.0;
            *t = Instant::now();
        };
        let stats = |db: &Connection| {
            for p in ["page_count", "freelist_count", "page_size"] {
                let _: i64 = db.query_row(&format!("PRAGMA {p}"), [], |r| r.get(0)).unwrap();
            }
        };
        stats(&db);
        note("1 three pragmas", &mut t);
        let tx = db.transaction().unwrap();
        let grp = |i: usize| if one_group { "g".to_string() } else { format!("g-{:06}", batch * N + i) };
        {
            let mut ins = tx.prepare_cached("INSERT INTO item VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(e, grp, id) DO UPDATE SET body = excluded.body, size = excluded.size").unwrap();
            for i in 0..N {
                ins.execute(params![0, grp(i), format!("s-{}", batch * N + i), "label", 1_000_000_000i64, 1_500_000_000i64, body, 420]).unwrap();
            }
            note("2 insert items", &mut t);
            let mut del = tx.prepare_cached("DELETE FROM attr WHERE e=?1 AND grp=?2 AND id=?3").unwrap();
            for i in 0..N {
                del.execute(params![0, grp(i), format!("s-{}", batch * N + i)]).unwrap();
            }
            note("3 delete no attributes", &mut t);
            let mut ins = tx.prepare_cached("INSERT INTO attr VALUES(?1,?2,?3,?4,?5,?6)").unwrap();
            for i in 0..N {
                ins.execute(params![0, grp(i), format!("s-{}", batch * N + i), 0, "authorization", "secret"]).unwrap();
            }
            note("4 insert attributes", &mut t);
            let mut meta = tx.prepare_cached("INSERT INTO total(e, grp, seen, items, size) VALUES(?1,?2,?3,(SELECT count(*) FROM item WHERE e=?1 AND grp=?2),(SELECT coalesce(sum(size),0) FROM item WHERE e=?1 AND grp=?2)) ON CONFLICT(e, grp) DO UPDATE SET items = excluded.items, size = excluded.size").unwrap();
            for i in 0..if one_group { 1 } else { N } {
                meta.execute(params![0, grp(i), batch as i64]).unwrap();
            }
            note("5 totals", &mut t);
        }
        stats(&tx);
        note("6 three pragmas in the transaction", &mut t);
        for i in 0..if one_group { 1 } else { N } {
            tx.execute("UPDATE total SET image = max(0, image + ?3) WHERE e=?1 AND grp=?2", params![0, grp(i), 1000]).unwrap();
        }
        note("7 updates, each prepared", &mut t);
        tx.commit().unwrap();
        note("8 commit", &mut t);
        db.execute_batch("PRAGMA wal_checkpoint(PASSIVE)").unwrap();
        note("9 checkpoint", &mut t);
    }
    for ((part, what), ms) in sums {
        if part != "between" {
            let b = best.entry(format!("{name}, {part}: {what}")).or_insert(f64::MAX);
            *b = b.min(ms);
        }
    }
}

fn main() {
    let mut best = BTreeMap::new();
    for _ in 0..2 {
        run("A as the project", "PRAGMA auto_vacuum=INCREMENTAL; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-16384;", false, &mut best);
        run("B no auto_vacuum", "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-16384;", false, &mut best);
        run("C one group", "PRAGMA auto_vacuum=INCREMENTAL; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-16384;", true, &mut best);
    }
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open("/tmp/speed.txt").unwrap();
    for (k, v) in best {
        writeln!(f, "{} {k}: {v:.2} ms", std::env::current_dir().unwrap().file_name().unwrap().display()).unwrap();
    }
}
