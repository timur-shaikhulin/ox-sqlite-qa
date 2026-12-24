// ox-sqlite, through its safe API: what orig.rs does, call by call.
use crate::{say, Engine, Held};
use ox_sqlite::{
    fts5_api, fts5_tokenizer, fts5_tokenizer_v2, sqlite3, sqlite3_context, sqlite3_index_info,
    sqlite3_module, sqlite3_rtree_geometry, sqlite3_rtree_query_info, sqlite3_stmt, sqlite3_value,
    sqlite3_vtab, sqlite3_vtab_cursor, Alloc, Error, Fts5Context, Fts5ExtensionApi, Fts5Tokenizer,
    Func, FunctionFlags, Handle, Library, Step, Void,
};
use std::any::Any;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

type Ctx = Option<Handle<sqlite3_context>>;
type Udf = Box<dyn Fn(&mut Library, Ctx, &[Handle<sqlite3_value>]) + Send + Sync>;
type Fin = Box<dyn Fn(&mut Library, Ctx) + Send + Sync>;

fn code(r: Result<(), Error>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => e.code,
    }
}
fn boxed(v: i32) -> Option<Box<dyn Any + Send>> {
    Some(Box::new(Held::new(v)))
}
fn number(p: Option<&mut (dyn Any + Send)>) -> Option<i32> {
    p.and_then(|p| p.downcast_ref::<Held>().map(|h| h.0))
}

fn answer_plain(v: i32) -> Option<Udf> {
    Some(Box::new(
        move |l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
            l.sqlite3_result_int(c.unwrap(), v)
        },
    ))
}
fn answer_held(v: i32) -> Option<Udf> {
    let h = Held::new(v);
    Some(Box::new(
        move |l: &mut Library, c: Ctx, _: &[Handle<sqlite3_value>]| {
            // (the whole value, or the closure holds a copy of the number only)
            let h = &h;
            l.sqlite3_result_int(c.unwrap(), h.0)
        },
    ))
}
/// The sum so far, changed by `by`.
fn add(l: &mut Library, c: Ctx, by: i32) -> i32 {
    let b = l.sqlite3_aggregate_context(c.unwrap(), 4).unwrap();
    let sum = i32::from_le_bytes(b[..4].try_into().unwrap()) + by;
    b[..4].copy_from_slice(&sum.to_le_bytes());
    sum
}
fn window_value(h: &Arc<Held>) -> Option<Fin> {
    let h = h.clone();
    Some(Box::new(move |l: &mut Library, c: Ctx| {
        let sum = add(l, c, 0);
        l.sqlite3_result_int(c.unwrap(), sum + h.0);
    }))
}
fn window_step(h: &Arc<Held>, sign: i32) -> Option<Udf> {
    let h = h.clone();
    Some(Box::new(
        move |l: &mut Library, c: Ctx, v: &[Handle<sqlite3_value>]| {
            let _ = &h;
            let by = l.sqlite3_value_int(v[0]);
            add(l, c, sign * by);
        },
    ))
}

fn module(v: i32, create: bool) -> sqlite3_module {
    let h = Arc::new(Held::new(v));
    let rows: Arc<Mutex<HashMap<Handle<sqlite3_vtab_cursor>, i64>>> = Default::default();
    let (r1, r2, r3, r4) = (rows.clone(), rows.clone(), rows.clone(), rows.clone());
    let (r5, h1) = (rows, h.clone());
    let connect = move |l: &mut Library,
                        db: Option<Handle<sqlite3>>,
                        _: &[Option<&CStr>],
                        vt: &mut Option<Handle<sqlite3_vtab>>,
                        _: &mut Option<CString>|
          -> i32 {
        let _ = &h1;
        if let Err(e) = l.sqlite3_declare_vtab(db.unwrap(), "CREATE TABLE x(v INTEGER)") {
            return e.code;
        }
        *vt = l.alloc_record::<sqlite3_vtab>();
        0
    };
    let gone = |l: &mut Library, vt: Option<Handle<sqlite3_vtab>>| -> i32 {
        l.free_record(vt.unwrap());
        0
    };
    // (one closure for both: a table by itself, as with one C function)
    let connect = Arc::new(connect);
    let mut m = sqlite3_module {
        iVersion: 1,
        xConnect: Some(connect.clone()),
        xBestIndex: Some(Arc::new(
            |_: &mut Library,
             _: Option<Handle<sqlite3_vtab>>,
             _: Option<Handle<sqlite3_index_info>>| 0,
        )),
        xDisconnect: Some(Arc::new(gone)),
        xOpen: Some(Arc::new(
            move |l: &mut Library,
                  _: Option<Handle<sqlite3_vtab>>,
                  cur: &mut Option<Handle<sqlite3_vtab_cursor>>| {
                *cur = l.alloc_record::<sqlite3_vtab_cursor>();
                r1.lock().unwrap().insert(cur.unwrap(), 0);
                0
            },
        )),
        xClose: Some(Arc::new(
            move |l: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                r2.lock().unwrap().remove(&cur.unwrap());
                l.free_record(cur.unwrap());
                0
            },
        )),
        xFilter: Some(Arc::new(
            move |_: &mut Library,
                  cur: Option<Handle<sqlite3_vtab_cursor>>,
                  _: i32,
                  _: Option<&CStr>,
                  _: &[Handle<sqlite3_value>]| {
                r3.lock().unwrap().insert(cur.unwrap(), 0);
                0
            },
        )),
        xNext: Some(Arc::new(
            move |_: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
                *r4.lock().unwrap().get_mut(&cur.unwrap()).unwrap() += 1;
                0
            },
        )),
        ..Default::default()
    };
    let r6 = r5.clone();
    m.xEof = Some(Arc::new(
        move |_: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>| {
            (r5.lock().unwrap()[&cur.unwrap()] > 0) as i32
        },
    ));
    m.xColumn = Some(Arc::new(
        move |l: &mut Library, _: Option<Handle<sqlite3_vtab_cursor>>, c: Ctx, _: i32| {
            l.sqlite3_result_int(c.unwrap(), h.0);
            0
        },
    ));
    m.xRowid = Some(Arc::new(
        move |_: &mut Library, cur: Option<Handle<sqlite3_vtab_cursor>>, out: &mut i64| {
            *out = r6.lock().unwrap()[&cur.unwrap()];
            0
        },
    ));
    if create {
        m.xCreate = Some(connect);
        m.xDestroy = Some(Arc::new(gone));
    }
    m
}

fn text(s: Option<&CStr>) -> String {
    match s {
        Some(s) => s.to_string_lossy().into_owned(),
        None => "NULL".into(),
    }
}

fn first_hook(
    l: &mut Library,
    db: Option<Handle<sqlite3>>,
    op: i32,
    t: Option<&CStr>,
    ids: [i64; 2],
) {
    say("first", format!("{op} {} {} {}", text(t), ids[0], ids[1]));
    let rows = AtomicI32::new(0);
    l.sqlite3_preupdate_hook(
        db.unwrap(),
        Some(Box::new(
            move |l: &mut Library,
                  db: Option<Handle<sqlite3>>,
                  op: i32,
                  _: Option<&CStr>,
                  t: Option<&CStr>,
                  old: i64,
                  new: i64| {
                say("second", format!("{op} {} {old} {new}", text(t)));
                if rows.fetch_add(1, Ordering::SeqCst) == 1 {
                    l.sqlite3_preupdate_hook(db.unwrap(), None);
                }
            },
        )),
    );
}

fn ext_a(l: &mut Library, _: Option<Handle<sqlite3>>, _: &mut Option<CString>) -> i32 {
    let rc = l.sqlite3_cancel_auto_extension(Some(ext_a));
    say("a: cancel", rc);
    let rc = code(l.sqlite3_auto_extension(Some(ext_b)));
    say("a: register b", rc);
    0
}
fn ext_b(l: &mut Library, db: Option<Handle<sqlite3>>, _: &mut Option<CString>) -> i32 {
    let f = answer_plain(2);
    code(l.sqlite3_create_function(db.unwrap(), "b", 0, FunctionFlags(1), f, None, None))
}
fn ext_n(l: &mut Library, _: Option<Handle<sqlite3>>, _: &mut Option<CString>) -> i32 {
    let rc = l.sqlite3_cancel_auto_extension(Some(ext_n));
    say("n: cancel", rc);
    match l.sqlite3_open(":memory:") {
        Ok(db) => {
            say("n: open", 0);
            let rc = code(l.sqlite3_close(db));
            say("n: close", rc);
        }
        Err(e) => say("n: open", e.code),
    }
    0
}
fn ext_r(l: &mut Library, _: Option<Handle<sqlite3>>, _: &mut Option<CString>) -> i32 {
    say("r", "reset");
    l.sqlite3_reset_auto_extension();
    0
}

pub struct Ox(Library<'static>);

impl Engine for Ox {
    type Db = Handle<sqlite3>;
    type St = Handle<sqlite3_stmt>;
    type Fts = Handle<fts5_api>;
    type Block = Handle<Alloc>;
    fn new() -> Self {
        Ox(Library::new())
    }
    fn open(&mut self) -> Self::Db {
        self.0.sqlite3_open(":memory:").expect("open")
    }
    fn close(&mut self, db: Self::Db) -> i32 {
        code(self.0.sqlite3_close(db))
    }
    fn exec(&mut self, db: Self::Db, sql: &str) -> i32 {
        code(self.0.sqlite3_exec(db, sql, None))
    }
    fn errmsg(&mut self, db: Self::Db) -> String {
        text(self.0.sqlite3_errmsg(db))
    }
    fn prepare(&mut self, db: Self::Db, sql: &str) -> Result<Self::St, i32> {
        match self.0.sqlite3_prepare_v2(db, Some(sql.as_bytes())) {
            Ok((st, _)) => Ok(st.expect("a statement")),
            Err(e) => Err(e.code),
        }
    }
    fn step(&mut self, st: Self::St) -> i32 {
        match self.0.sqlite3_step(st) {
            Ok(Step::Row) => 100,
            Ok(Step::Done) => 101,
            Err(e) => e.code,
        }
    }
    fn columns(&mut self, st: Self::St) -> i32 {
        self.0.sqlite3_column_count(st)
    }
    fn column(&mut self, st: Self::St, i: i32) -> String {
        text(self.0.sqlite3_column_text(st, i))
    }
    fn real(&mut self, st: Self::St) -> Option<u64> {
        let is = self.0.sqlite3_column_type(st, 0).0 == 2;
        is.then(|| self.0.sqlite3_column_double(st, 0).to_bits())
    }
    fn bind_real(&mut self, st: Self::St, i: i32, v: f64) {
        assert_eq!(code(self.0.sqlite3_bind_double(st, i, v)), 0);
    }
    fn bind_held(&mut self, st: Self::St, i: i32, v: i32) -> i32 {
        code(self.0.sqlite3_bind_pointer(st, i, boxed(v), "held"))
    }
    fn clear(&mut self, st: Self::St) -> i32 {
        code(self.0.sqlite3_clear_bindings(st))
    }
    fn reset(&mut self, st: Self::St) -> i32 {
        code(self.0.sqlite3_reset(st))
    }
    fn finalize(&mut self, st: Self::St) -> i32 {
        code(self.0.sqlite3_finalize(st))
    }
    fn malloc(&mut self, n: u64) -> Option<Handle<Alloc>> {
        self.0.sqlite3_malloc64(n)
    }
    fn free(&mut self, p: Handle<Alloc>) {
        self.0.sqlite3_free(p)
    }
    fn fill(&mut self, p: Handle<Alloc>, n: usize, with: u8) {
        self.0.alloc_bytes(p, n).fill(with)
    }
    fn used(&mut self) -> i64 {
        self.0.sqlite3_memory_used()
    }
    fn limit(&mut self, n: i64) {
        self.0.sqlite3_hard_heap_limit64(n);
    }

    fn function(&mut self, db: Self::Db, name: &str, enc: i32, v: i32) -> i32 {
        let f = answer_plain(v);
        code(
            self.0
                .sqlite3_create_function(db, name, 0, FunctionFlags(enc), f, None, None),
        )
    }
    fn function16(&mut self, db: Self::Db, name: &str, enc: i32, v: i32) -> i32 {
        let n: Vec<u16> = name.encode_utf16().collect();
        let (enc, f) = (FunctionFlags(enc), answer_plain(v));
        code(
            self.0
                .sqlite3_create_function16(db, Some(&n), 0, enc, f, None, None),
        )
    }
    fn function_v2(&mut self, db: Self::Db, name: &str, enc: i32, v: i32) -> i32 {
        let (enc, f) = (FunctionFlags(enc), answer_held(v));
        code(
            self.0
                .sqlite3_create_function_v2(db, name, 0, enc, f, None, None),
        )
    }
    fn delete_function(&mut self, db: Self::Db, name: &str, enc: i32) -> i32 {
        let (args, enc) = ((name == "w") as i32, FunctionFlags(enc));
        code(
            self.0
                .sqlite3_create_function_v2(db, name, args, enc, None, None, None),
        )
    }
    fn window(&mut self, db: Self::Db, name: &str, enc: i32, v: i32, whole: bool) -> i32 {
        let h = Arc::new(Held::new(v));
        let inverse = if whole { window_step(&h, -1) } else { None };
        code(self.0.sqlite3_create_window_function(
            db,
            name,
            1,
            FunctionFlags(enc),
            window_step(&h, 1),
            window_value(&h),
            window_value(&h),
            inverse,
        ))
    }
    fn geometry(&mut self, db: Self::Db, name: &str) -> i32 {
        code(self.0.sqlite3_rtree_geometry_callback(
            db,
            name,
            Some(Box::new(
                |_: &mut Library,
                 _: Option<Handle<sqlite3_rtree_geometry>>,
                 _: &[f64],
                 res: &mut i32| {
                    *res = 1;
                    0
                },
            )),
        ))
    }
    fn query(&mut self, db: Self::Db, name: &str, v: i32) -> i32 {
        let h = Held::new(v);
        code(self.0.sqlite3_rtree_query_callback(
            db,
            name,
            Some(Box::new(
                move |l: &mut Library, q: Option<Handle<sqlite3_rtree_query_info>>| {
                    let h = &h;
                    let q = q.unwrap();
                    let (level, coord) = {
                        let v = l.view(q);
                        (v.iLevel(), v.aCoord())
                    };
                    let from: f64 = l.get(coord.unwrap(), 0);
                    let within = level > 0 || from >= f64::from(h.0);
                    let mut v = l.view_mut(q);
                    v.set_eWithin(within as i32);
                    v.set_rScore(1.0);
                    0
                },
            )),
        ))
    }
    fn module(&mut self, db: Self::Db, name: &str, v: i32, create: bool) -> i32 {
        code(self.0.sqlite3_create_module_v2(db, name, module(v, create)))
    }
    fn drop_modules(&mut self, db: Self::Db, keep: Option<&[&str]>) -> i32 {
        match keep {
            None => code(self.0.sqlite3_drop_modules(db, None)),
            Some(k) => {
                let names: Vec<CString> = k.iter().map(|s| CString::new(*s).unwrap()).collect();
                let list: Vec<&CStr> = names.iter().map(|s| s.as_c_str()).collect();
                code(self.0.sqlite3_drop_modules(db, Some(&list)))
            }
        }
    }
    fn set_data(&mut self, db: Self::Db, name: &str, v: Option<i32>) -> i32 {
        code(self.0.sqlite3_set_clientdata(db, name, v.and_then(boxed)))
    }
    fn data(&mut self, db: Self::Db, name: &str) -> String {
        match number(self.0.sqlite3_get_clientdata(db, name)) {
            Some(n) => n.to_string(),
            None => "none".into(),
        }
    }
    fn install(&mut self, db: Self::Db) {
        let aux = |l: &mut Library, c: Ctx, v: &[Handle<sqlite3_value>]| {
            let c = c.unwrap();
            let i = l.sqlite3_value_int(v[0]);
            let answer = match number(l.sqlite3_get_auxdata(c, i)) {
                Some(n) => n,
                None => {
                    let new = l.sqlite3_value_int(v[2]);
                    l.sqlite3_set_auxdata(c, i, boxed(new));
                    -new
                }
            };
            l.sqlite3_result_int(c, answer);
        };
        let aux_two = |l: &mut Library, c: Ctx, v: &[Handle<sqlite3_value>]| {
            let c = c.unwrap();
            let i = l.sqlite3_value_int(v[0]);
            l.sqlite3_set_auxdata(c, i, boxed(1));
            l.sqlite3_set_auxdata(c, i, boxed(2));
            let n = number(l.sqlite3_get_auxdata(c, i)).unwrap_or(-1);
            l.sqlite3_result_int(c, n);
        };
        let make = |l: &mut Library, c: Ctx, v: &[Handle<sqlite3_value>]| {
            let n = l.sqlite3_value_int(v[0]);
            l.sqlite3_result_pointer(c.unwrap(), boxed(n), "held");
        };
        let unbox = |l: &mut Library, c: Ctx, v: &[Handle<sqlite3_value>]| {
            let n = number(l.sqlite3_value_pointer(v[0], "held")).unwrap_or(-1);
            l.sqlite3_result_int(c.unwrap(), n);
        };
        let unbox_other = |l: &mut Library, c: Ctx, v: &[Handle<sqlite3_value>]| {
            let n = number(l.sqlite3_value_pointer(v[0], "other")).unwrap_or(-1);
            l.sqlite3_result_int(c.unwrap(), n);
        };
        let all: Vec<(&str, i32, Udf)> = vec![
            ("aux", 3, Box::new(aux)),
            ("aux_two", 2, Box::new(aux_two)),
            ("box", 1, Box::new(make)),
            ("unbox", 1, Box::new(unbox)),
            ("unbox_other", 1, Box::new(unbox_other)),
        ];
        for (name, args, f) in all {
            let one = FunctionFlags(1);
            let r = self
                .0
                .sqlite3_create_function(db, name, args, one, Some(f), None, None);
            assert_eq!(code(r), 0);
        }
    }
    fn autovacuum(&mut self, db: Self::Db, v: Option<i32>) -> i32 {
        let Some(v) = v else {
            return code(self.0.sqlite3_autovacuum_pages(db, None));
        };
        let h = Held::new(v);
        code(self.0.sqlite3_autovacuum_pages(
            db,
            Some(Box::new(
                move |_: &mut Library, schema: Option<&CStr>, size: u32, free: u32, page: u32| {
                    let h = &h;
                    say("asked", format!("{} {size} {free} {page}", text(schema)));
                    free.min(h.0 as u32)
                },
            )),
        ))
    }
    fn preupdate(&mut self, db: Self::Db) {
        self.0.sqlite3_preupdate_hook(
            db,
            Some(Box::new(
                |l: &mut Library,
                 db: Option<Handle<sqlite3>>,
                 op: i32,
                 _: Option<&CStr>,
                 t: Option<&CStr>,
                 old: i64,
                 new: i64| first_hook(l, db, op, t, [old, new]),
            )),
        );
    }
    fn auto(&mut self, which: char) -> i32 {
        code(match which {
            'a' => self.0.sqlite3_auto_extension(Some(ext_a)),
            'b' => self.0.sqlite3_auto_extension(Some(ext_b)),
            'n' => self.0.sqlite3_auto_extension(Some(ext_n)),
            _ => self.0.sqlite3_auto_extension(Some(ext_r)),
        })
    }
    fn auto_reset(&mut self) {
        self.0.sqlite3_reset_auto_extension()
    }
    fn fts5(&mut self, db: Self::Db) -> Handle<fts5_api> {
        let place = self.0.sqlite3_malloc64(8).unwrap();
        self.0.alloc_bytes(place, 8).fill(0);
        let st = self.prepare(db, "SELECT fts5(?1)").unwrap();
        let p: Option<Box<dyn Any + Send>> = Some(Box::new(place));
        let rc = code(self.0.sqlite3_bind_pointer(st, 1, p, "fts5_api_ptr"));
        assert_eq!(rc, 0);
        self.step(st);
        self.finalize(st);
        let api = self.0.handle_at::<fts5_api>(place.cast(), 0);
        self.0.sqlite3_free(place);
        api.expect("fts5_api")
    }
    fn fts5_add(&mut self, api: Handle<fts5_api>, kind: u8, name: &str) -> i32 {
        let create = |_: &mut Library,
                      _: &[Option<&CStr>],
                      _: &mut Option<Handle<Fts5Tokenizer>>|
         -> i32 { 1 };
        let delete = |_: &mut Library, _: Option<Handle<Fts5Tokenizer>>| {};
        match kind {
            0 => {
                let t = fts5_tokenizer {
                    xCreate: Some(Arc::new(create)),
                    xDelete: Some(Arc::new(delete)),
                    xTokenize: Some(Arc::new(
                        |_: &mut Library,
                         _: Option<Handle<Fts5Tokenizer>>,
                         _: Option<Handle<Void>>,
                         _: i32,
                         _: &[u8],
                         _: Option<Handle<Func>>| 0,
                    )),
                };
                self.0.fts5_api_xCreateTokenizer(api, api, name, t)
            }
            1 => {
                // (its xTokenize is never called: xCreate fails)
                let t = fts5_tokenizer_v2 {
                    iVersion: 2,
                    xCreate: Some(Arc::new(create)),
                    xDelete: Some(Arc::new(delete)),
                    ..Default::default()
                };
                self.0.fts5_api_xCreateTokenizer_v2(api, api, name, t)
            }
            _ => self.0.fts5_api_xCreateFunction(
                api,
                api,
                name,
                Some(Box::new(
                    |l: &mut Library,
                     _: Option<Handle<Fts5ExtensionApi>>,
                     _: Option<Handle<Fts5Context>>,
                     c: Ctx,
                     _: &[Handle<sqlite3_value>]| {
                        l.sqlite3_result_int(c.unwrap(), 42)
                    },
                )),
            ),
        }
    }
}
