//! ox-sqlite, through its safe API: one `Library` for each number the case
//! uses. Files are opened with the default VFS.
use crate::{Con, Engine};
use ox_sqlite::{
    sqlite3, sqlite3_snapshot, CheckpointMode, Config, Error, FileControl, Handle, Library, Step,
};

/// As many as a case uses.
const LIBRARIES: usize = 8;

pub struct Ox {
    libs: Vec<Library<'static>>,
    dbs: Vec<(usize, Handle<sqlite3>)>,
    snaps: Vec<Option<Handle<sqlite3_snapshot>>>,
}

impl Ox {
    pub fn new() -> Ox {
        Ox {
            libs: (0..LIBRARIES).map(|_| Library::new()).collect(),
            dbs: Vec::new(),
            snaps: Vec::new(),
        }
    }
}

fn rc<T>(r: Result<T, Error>) -> i32 {
    match r {
        Ok(_) => 0,
        Err(e) => e.code,
    }
}

impl Engine for Ox {
    fn single_thread(&mut self) -> i32 {
        let mut worst = 0;
        for l in &mut self.libs {
            worst = worst.max(rc(
                l.sqlite3_config(Config::SQLITE_CONFIG_SINGLETHREAD, &mut [])
            ));
        }
        worst
    }
    fn open(&mut self, lib: usize, path: &str) -> Con {
        let db = self.libs[lib].sqlite3_open(path).expect("open");
        self.dbs.push((lib, db));
        self.snaps.push(None);
        self.dbs.len() - 1
    }
    fn close(&mut self, c: Con) -> i32 {
        let (l, db) = self.dbs[c];
        rc(self.libs[l].sqlite3_close(db))
    }
    fn exec(&mut self, c: Con, sql: &str) -> i32 {
        let (l, db) = self.dbs[c];
        rc(self.libs[l].sqlite3_exec(db, sql, None))
    }
    fn get(&mut self, c: Con, sql: &str) -> String {
        let (l, db) = self.dbs[c];
        let l = &mut self.libs[l];
        let st = match l.sqlite3_prepare_v2(db, Some(sql.as_bytes())) {
            Ok((Some(st), _)) => st,
            Ok((None, _)) => return "no statement".to_string(),
            Err(e) => return format!("err {}", e.code),
        };
        let stepped = l.sqlite3_step(st);
        let out = match stepped {
            Ok(Step::Row) => match l.sqlite3_column_text(st, 0) {
                Some(t) => t.to_string_lossy().into_owned(),
                None => "NULL".to_string(),
            },
            Ok(Step::Done) => "no row".to_string(),
            Err(e) => format!("err {}", e.code),
        };
        let _ = l.sqlite3_finalize(st);
        out
    }
    fn control(&mut self, c: Con, op: i32, value: i32) -> (i32, i32) {
        let (l, db) = self.dbs[c];
        let mut v = value.to_le_bytes();
        let r = self.libs[l].sqlite3_file_control(db, Some("main"), FileControl(op), &mut v);
        (rc(r), i32::from_le_bytes(v))
    }
    fn checkpoint(&mut self, c: Con, mode: i32) -> String {
        let (l, db) = self.dbs[c];
        match self.libs[l].sqlite3_wal_checkpoint_v2(db, Some("main"), CheckpointMode(mode)) {
            Ok((log, copied)) => format!("{log}/{copied}"),
            Err(e) => format!("err {}", e.code),
        }
    }
    fn snapshot(&mut self, c: Con) -> i32 {
        let (l, db) = self.dbs[c];
        match self.libs[l].sqlite3_snapshot_get(db, "main") {
            Ok(s) => {
                self.snaps[c] = Some(s);
                0
            }
            Err(e) => e.code,
        }
    }
    fn snapshot_open(&mut self, c: Con) -> i32 {
        let (l, db) = self.dbs[c];
        let s = self.snaps[c].expect("no snapshot");
        rc(self.libs[l].sqlite3_snapshot_open(db, "main", s))
    }
    fn snapshot_recover(&mut self, c: Con) -> i32 {
        let (l, db) = self.dbs[c];
        rc(self.libs[l].sqlite3_snapshot_recover(db, "main"))
    }
}
