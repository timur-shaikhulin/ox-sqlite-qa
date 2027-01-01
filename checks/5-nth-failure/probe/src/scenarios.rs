//! What is written while something fails. A scenario does one transaction `tx` several times. Each
//! adds 1 to c.n, so the state of a file is a number: how often the transaction is in it.
//! {n} in the SQL is that number before the transaction, {m} is {n} + 1, {dir} the folder.
//! A statement with `!` in front must fail with SQLITE_CONSTRAINT, and the transaction goes on.

pub struct Scenario {
    pub name: &'static str,
    /// the journal modes it runs in
    pub journals: &'static [&'static str],
    /// more for the prepared file (made by SQLite in C), before and after the usual tables
    pub first: &'static str,
    pub seed: &'static str,
    /// the program's settings on its connection
    pub conn: &'static [&'static str],
    pub tx: &'static [&'static str],
    /// "T": the transaction. "R": one that adds `GROW` and rolls back. Else a statement that changes nothing in the content
    pub steps: &'static [&'static str],
    /// the database is first left by a program that ends in the middle of its second transaction:
    /// 1: a program with the engine under test, 2: with SQLite in C
    pub crash: u8,
    pub vfs_unix: bool,
    /// a second file, attached as x
    pub aux: bool,
}

const TXN: &[&str] = &[
    "BEGIN",
    "INSERT INTO t(k,a,b) WITH RECURSIVE s(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM s WHERE i<25)
       SELECT 100000*({n}+1)+i, printf('new %d %d',{n},i), printf('%0*d', i*91%1900+1, i) FROM s",
    "UPDATE t SET a=a||'-{n}', b=substr(b,1,length(b)/2)||'y' WHERE id%4=0",
    "DELETE FROM t WHERE id%11={n}",
    "UPDATE c SET n=n+1",
    "COMMIT",
];
const SMALL: &[&str] = &["PRAGMA cache_size=8"];
const BASE: Scenario = Scenario {
    name: "", journals: &["delete", "wal"], first: "", seed: "", conn: SMALL, tx: TXN, steps: &["T", "T"],
    crash: 0, vfs_unix: false, aux: false,
};

/// Much more than the cache holds: the file is longer before the transaction is at its end.
pub const GROW: &str = "INSERT INTO t(k,a,b) WITH RECURSIVE s(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM s WHERE i<60)
  SELECT 5000000+i, 'longer', printf('%01500d', i) FROM s";

/// Here no file is made shorter, in SQLite in C as well; anywhere else it is a fault of the check.
/// (The file of the transaction that commits does not get shorter, and in DELETE mode the journal is deleted.)
pub const NO_TRUNCATE: &[(&str, &str)] = &[
    ("txn", "delete"), ("spill", "delete"), ("spill", "persist"), ("auto", "delete"), ("stmt", "delete"), ("ddl", "delete"),
    ("fts", "delete"), ("attach", "delete"), ("excl", "delete"), ("unixvfs", "delete"),
];

pub const TABLES: &str = "
CREATE TABLE c(n INTEGER NOT NULL);
INSERT INTO c VALUES(0);
CREATE TABLE t(id INTEGER PRIMARY KEY, k INTEGER UNIQUE, a TEXT, b TEXT);
CREATE INDEX t_a ON t(a);
INSERT INTO t WITH RECURSIVE s(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM s WHERE i<150)
  SELECT i, i*10, printf('row %05d', i*7919%1000), printf('%0*d', i*137%1900+1, i) FROM s;
";

pub const ALL: &[Scenario] = &[
    // pages stay in the cache until the commit
    Scenario { name: "txn", conn: &[], ..BASE },
    // the cache is too small: pages are written before the commit
    Scenario { name: "spill", journals: &["delete", "truncate", "persist", "wal"], ..BASE },
    // without BEGIN: one statement with a trigger that changes several tables
    Scenario {
        name: "auto",
        seed: "CREATE TABLE go(x);
               CREATE TRIGGER go_ AFTER INSERT ON go BEGIN
                 UPDATE c SET n=n+1;
                 UPDATE t SET a=a||'g' WHERE id%9=new.x;
                 DELETE FROM t WHERE id%13=new.x;
                 INSERT OR REPLACE INTO t(id,k,a) VALUES(10+new.x, 200+new.x*10, 'g');
               END;",
        tx: &["INSERT INTO go VALUES({n})"],
        ..BASE
    },
    // a statement that fails half way, and savepoints: statement journals
    Scenario {
        name: "stmt",
        tx: &[
            "BEGIN",
            "!UPDATE t SET k=CASE WHEN id=140 THEN 1000010 ELSE k+1000000 END",
            "SAVEPOINT a",
            "UPDATE t SET a=a||'s{n}' WHERE id%5=1",
            "SAVEPOINT b",
            "DELETE FROM t WHERE id>20",
            "INSERT INTO t(id,k,a) VALUES(9000+{n},-{n}-1,'gone')",
            "ROLLBACK TO b",
            "RELEASE a",
            "INSERT INTO t(id,k,a) VALUES(8000+{n},-{n}-1,'kept')",
            "UPDATE c SET n=n+1",
            "COMMIT",
        ],
        ..BASE
    },
    // the transaction between the two has made the file longer, and is rolled back: it gets shorter
    Scenario { name: "rollback", journals: &["delete", "truncate", "persist", "wal"], steps: &["T", "R", "T"], ..BASE },
    Scenario {
        name: "ddl",
        seed: "CREATE TABLE r0(x); INSERT INTO r0 VALUES(1);
               CREATE TABLE old0 AS SELECT * FROM t WHERE id<30; CREATE TABLE old1 AS SELECT * FROM t WHERE id<30;",
        tx: &[
            "BEGIN",
            "CREATE TABLE d{n}(x TEXT PRIMARY KEY, y) WITHOUT ROWID",
            "INSERT INTO d{n} SELECT printf('%d-%d',id,{n}), b FROM t WHERE id<30",
            "CREATE INDEX i{n} ON t(b)",
            "ALTER TABLE t ADD COLUMN z{n} DEFAULT 'q{n}'",
            "ALTER TABLE t RENAME COLUMN z{n} TO y{n}",
            "ALTER TABLE r{n} RENAME TO r{m}",
            "DROP TABLE IF EXISTS old{n}",
            "UPDATE c SET n=n+1",
            "COMMIT",
        ],
        ..BASE
    },
    Scenario { name: "vacuum", seed: "DELETE FROM t WHERE id BETWEEN 30 AND 70;", steps: &["T", "VACUUM", "T"], ..BASE },
    // the file gets shorter at each commit
    Scenario {
        name: "autovac",
        first: "PRAGMA auto_vacuum=FULL;",
        tx: &[
            "BEGIN",
            "DELETE FROM t WHERE id BETWEEN 25*{n}+1 AND 25*{n}+20",
            "INSERT INTO t(k,a,b) VALUES(-{n}-1, 'one', printf('%05000d', {n}))",
            "UPDATE c SET n=n+1",
            "COMMIT",
        ],
        ..BASE
    },
    // full-text search and R-Tree
    Scenario {
        name: "fts",
        seed: "CREATE VIRTUAL TABLE f USING fts5(x);
               INSERT INTO f(rowid,x) SELECT id, a||' word'||(id%7) FROM t WHERE id<60;
               CREATE VIRTUAL TABLE r USING rtree(id,x0,x1);
               INSERT INTO r SELECT id, id, id+1.5 FROM t WHERE id<60;",
        tx: &[
            "BEGIN",
            "INSERT INTO f(rowid,x) SELECT id+1000*({n}+1), a||' word'||(id%7) FROM t WHERE id<20",
            "DELETE FROM f WHERE rowid%10={n}",
            "INSERT INTO f(f) VALUES('optimize')",
            "INSERT INTO r SELECT id+1000*({n}+1), id, id+1.5 FROM t WHERE id<40",
            "DELETE FROM r WHERE id%9={n}",
            "UPDATE c SET n=n+1",
            "COMMIT",
        ],
        ..BASE
    },
    // one transaction over two files: both have it or none (SQLite does not promise that in WAL mode)
    Scenario {
        name: "attach",
        journals: &["delete"],
        conn: &["PRAGMA cache_size=8", "ATTACH '{dir}/aux.db' AS x"],
        tx: &[
            "BEGIN",
            "UPDATE t SET a=a||'-{n}' WHERE id%4=0",
            "UPDATE x.t SET a=a||'+{n}' WHERE id%4=1",
            "DELETE FROM x.t WHERE id%11={n}",
            "UPDATE c SET n=n+1",
            "UPDATE x.c SET n=n+1",
            "COMMIT",
        ],
        aux: true,
        ..BASE
    },
    // the faults also meet the recovery of what a killed program left: a journal to roll back, or
    // a log with a commit and half a transaction
    Scenario { name: "recover", steps: &["T"], crash: 1, ..BASE },
    Scenario { name: "takeover", steps: &["T"], crash: 2, ..BASE },
    Scenario {
        name: "ckpt",
        journals: &["wal"],
        conn: &["PRAGMA cache_size=8", "PRAGMA wal_autocheckpoint=10"],
        steps: &["T", "PRAGMA wal_checkpoint(TRUNCATE)", "T", "PRAGMA wal_checkpoint(RESTART)", "T"],
        ..BASE
    },
    // from one journal mode to the other and back
    Scenario { name: "mode", journals: &["delete"], steps: &["T", "PRAGMA journal_mode=WAL", "T", "PRAGMA journal_mode=DELETE", "T"], ..BASE },
    Scenario { name: "excl", conn: &["PRAGMA cache_size=8", "PRAGMA locking_mode=EXCLUSIVE"], ..BASE },
    Scenario { name: "unixvfs", vfs_unix: true, ..BASE },
];
