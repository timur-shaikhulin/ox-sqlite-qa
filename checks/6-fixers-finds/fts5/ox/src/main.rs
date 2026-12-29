//! What orig/ does, through ox-sqlite's methods.
use ox_sqlite::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;

static OUT: Mutex<String> = Mutex::new(String::new());
static FREED: AtomicUsize = AtomicUsize::new(0);

struct Kept(#[allow(dead_code)] i32);
impl Drop for Kept {
    fn drop(&mut self) {
        FREED.fetch_add(1, SeqCst);
    }
}

type Api = Option<Handle<Fts5ExtensionApi>>;
type Fts = Option<Handle<Fts5Context>>;
type Ctx = Option<Handle<sqlite3_context>>;

fn positions(l: &mut Library, x: Api, f: Fts, _: Ctx, _: &[Handle<sqlite3_value>]) {
    let (x, f) = (x.unwrap(), f.unwrap());
    let it = l.alloc_record::<Fts5PhraseIter>().unwrap();
    let mut s = String::new();
    let (_, mut col, mut off) = l.Fts5ExtensionApi_xPhraseFirst(x, f, 0, it);
    while col >= 0 {
        s += &format!(" {col}.{off}");
        l.Fts5ExtensionApi_xPhraseNext(x, f, it, &mut col, &mut off);
    }
    l.free_record(it);
    OUT.lock().unwrap().push_str(&s);
}

fn columns(l: &mut Library, x: Api, f: Fts, _: Ctx, _: &[Handle<sqlite3_value>]) {
    let (x, f) = (x.unwrap(), f.unwrap());
    let it = l.alloc_record::<Fts5PhraseIter>().unwrap();
    let mut s = String::new();
    let (_, mut col) = l.Fts5ExtensionApi_xPhraseFirstColumn(x, f, 0, it);
    while col >= 0 {
        s += &format!(" {col}");
        l.Fts5ExtensionApi_xPhraseNextColumn(x, f, it, &mut col);
    }
    l.free_record(it);
    OUT.lock().unwrap().push_str(&s);
}

/// For each row: the value of the row before, and a new one in its place.
/// What comes back is a `Handle<Void>`, not the value; that is what is said here.
fn keep(l: &mut Library, x: Api, f: Fts, clear: i32) {
    let (x, f) = (x.unwrap(), f.unwrap());
    let before = l.Fts5ExtensionApi_xGetAuxdata(x, f, clear);
    OUT.lock().unwrap().push_str(if before.is_none() { " none" } else { " Handle<Void>" });
    l.Fts5ExtensionApi_xSetAuxdata(x, f, Some(Box::new(Kept(1))));
}

/// The same with a block of the library's memory, as C programs do it.
fn keep_block(l: &mut Library, x: Api, f: Fts, _: Ctx, _: &[Handle<sqlite3_value>]) {
    let (x, f) = (x.unwrap(), f.unwrap());
    let p: Handle<Alloc> = match l.Fts5ExtensionApi_xGetAuxdata(x, f, 0) {
        Some(p) => p.cast(),
        None => {
            let p = l.sqlite3_malloc64(1).unwrap();
            l.alloc_bytes(p, 1).fill(0);
            l.Fts5ExtensionApi_xSetAuxdata(x, f, Some(Box::new(p)));
            p
        }
    };
    l.alloc_bytes(p, 1)[0] += 1;
    let n = l.alloc_bytes(p, 1)[0];
    OUT.lock().unwrap().push_str(&format!(" {n}"));
}

fn main() {
    let mut l = Library::new();
    for detail in ["full", "column"] {
        let d = l.sqlite3_open(b":memory:").unwrap();
        let place = l.sqlite3_malloc64(8).unwrap();
        l.alloc_bytes(place, 8).fill(0);
        let st = l.sqlite3_prepare_v2(d, Some(b"SELECT fts5(?1)")).unwrap().0.unwrap();
        l.sqlite3_bind_pointer(st, 1, Some(Box::new(place)), c"fts5_api_ptr").unwrap();
        let _ = l.sqlite3_step(st);
        let _ = l.sqlite3_finalize(st);
        let api = l.handle_at::<fts5_api>(place.cast(), 0).unwrap();
        l.sqlite3_free(place);
        l.fts5_api_xCreateFunction(api, api, c"positions", Some(Box::new(positions)));
        l.fts5_api_xCreateFunction(api, api, c"columns", Some(Box::new(columns)));
        l.fts5_api_xCreateFunction(api, api, c"keep_block", Some(Box::new(keep_block)));
        l.fts5_api_xCreateFunction(api, api, c"keep0", Some(Box::new(|l: &mut Library, x: Api, f: Fts, _: Ctx, _: &[Handle<sqlite3_value>]| keep(l, x, f, 0))));
        l.fts5_api_xCreateFunction(api, api, c"keep1", Some(Box::new(|l: &mut Library, x: Api, f: Fts, _: Ctx, _: &[Handle<sqlite3_value>]| keep(l, x, f, 1))));
        l.sqlite3_exec(d, format!("CREATE VIRTUAL TABLE t USING fts5(p, q, r, s, detail={detail});
            INSERT INTO t VALUES ('no', 'x a b x c x', 'd x x', 'x');
            CREATE VIRTUAL TABLE u USING fts5(p); INSERT INTO u VALUES ('x'), ('x'), ('x');").as_bytes(), None).unwrap();
        let say = |case: &str| println!("{case}\t{}", std::mem::take(&mut *OUT.lock().unwrap()).trim());
        if detail == "full" {
            let sql = b"SELECT highlight(t, 1, '[', ']') || ' ' || round(bm25(t), 3) FROM t WHERE t MATCH 'x'";
            let st = l.sqlite3_prepare_v2(d, Some(sql)).unwrap().0.unwrap();
            let _ = l.sqlite3_step(st);
            let text = l.sqlite3_column_text(st, 0).map(|t| String::from_utf8_lossy(t.to_bytes()).into_owned());
            let _ = l.sqlite3_finalize(st);
            OUT.lock().unwrap().push_str(&text.unwrap_or_default());
            say("control_builtin_functions");
            l.sqlite3_exec(d, b"SELECT positions(t) FROM t WHERE t MATCH 'x'", None).unwrap();
            say("phrase_next");
        }
        l.sqlite3_exec(d, b"SELECT columns(t) FROM t WHERE t MATCH 'x'", None).unwrap();
        say(&format!("phrase_next_column_detail_{detail}"));
        if detail == "full" {
            l.sqlite3_exec(d, b"SELECT keep_block(u) FROM u WHERE u MATCH 'x'", None).unwrap();
            say("auxdata_library_memory");
            for clear in [0, 1] {
                FREED.store(0, SeqCst);
                l.sqlite3_exec(d, format!("SELECT keep{clear}(u) FROM u WHERE u MATCH 'x'").as_bytes(), None).unwrap();
                if clear == 1 {
                    say("auxdata_read_back");
                }
                OUT.lock().unwrap().clear();
                println!("auxdata_freed_with_clear_{clear}\t{} of 3 after the query", FREED.load(SeqCst));
            }
        }
        l.sqlite3_close(d).unwrap();
    }
}
