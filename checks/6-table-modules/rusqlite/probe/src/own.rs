// A table that the program writes itself, in both libraries' ways: ox-rusqlite's
// traits are safe, get names as bytes and have no borrowed cursor. All that
// the table does is in Store and Cursor.
use rusqlite::types::{Value, ValueRef};
use rusqlite::vtab::{
    Context, CreateVTab, Filters, IndexConstraintOp, IndexInfo, Inserts, Module, TransactionVTab, UpdateVTab, Updates, VTab,
    VTabConnection, VTabCursor, VTabKind,
};
use rusqlite::{Connection, Error, Result};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::{c_int, CStr};
use std::sync::{Arc, Mutex};

type Rows = BTreeMap<i64, [Value; 2]>;

/// The rows, and what the library has asked for.
#[derive(Default)]
pub struct Store {
    rows: Rows,
    before: Option<Rows>,
    pub told: Vec<String>,
}

pub type Shared = Arc<Mutex<Store>>;

// (the original keeps its own part at the start of both)
#[repr(C)]
pub struct Table {
    #[cfg(feature = "original")]
    base: rusqlite::ffi::sqlite3_vtab,
    store: Shared,
}

#[repr(C)]
pub struct Cursor {
    #[cfg(feature = "original")]
    base: rusqlite::ffi::sqlite3_vtab_cursor,
    store: Shared,
    rows: Vec<(i64, [Value; 2])>,
    at: usize,
}

fn refused(text: &str) -> Error {
    Error::ModuleError(text.into())
}

impl Table {
    fn new(store: Shared) -> Table {
        Table {
            #[cfg(feature = "original")]
            base: Default::default(),
            store,
        }
    }

    fn tell(&self, text: String) {
        self.store.lock().unwrap().told.push(text);
    }

    fn plan(&self, info: &mut IndexInfo) -> Result<bool> {
        let mut plan = 0;
        let mut used = None;
        for (i, c) in info.constraints().enumerate() {
            if !c.is_usable() || c.column() != -1 {
                continue;
            }
            let how = match c.operator() {
                IndexConstraintOp::SQLITE_INDEX_CONSTRAINT_EQ => 1,
                IndexConstraintOp::SQLITE_INDEX_CONSTRAINT_GT => 2,
                _ => continue,
            };
            if plan != 1 {
                (plan, used) = (how, Some(i));
            }
        }
        if let Some(i) = used {
            let mut u = info.constraint_usage(i);
            u.set_argv_index(1);
            u.set_omit(plan == 1);
        }
        let by_rowid = info.num_of_order_by() == 1 && info.order_bys().all(|o| o.column() == -1 && !o.is_order_by_desc());
        info.set_order_by_consumed(by_rowid);
        info.set_idx_num(plan);
        let _ = info.set_idx_str(["all", "one", "after"][plan as usize]);
        info.set_estimated_cost([1000.0, 1.0, 400.0][plan as usize]);
        info.set_estimated_rows([1000, 1, 400][plan as usize]);
        self.tell(format!("plan {plan} ordered {by_rowid} columns {:x}", info.col_used()));
        Ok(true)
    }

    fn cursor(&self) -> Cursor {
        Cursor {
            #[cfg(feature = "original")]
            base: Default::default(),
            store: self.store.clone(),
            rows: vec![],
            at: 0,
        }
    }
}

impl Cursor {
    fn start(&mut self, plan: c_int, name: &str, args: &Filters<'_>) -> Result<()> {
        let mut s = self.store.lock().unwrap();
        let given: Vec<Value> = args.iter().map(Value::try_from).collect::<std::result::Result<_, _>>()?;
        s.told.push(format!("filter {plan} {name} {given:?}"));
        self.at = 0;
        self.rows = match (plan, given.first()) {
            (0, _) => s.rows.iter().map(|(k, v)| (*k, v.clone())).collect(),
            (1, Some(Value::Integer(k))) => s.rows.get(k).map(|v| (*k, v.clone())).into_iter().collect(),
            (1, _) => vec![],
            (_, Some(Value::Integer(k))) => s.rows.iter().filter(|r| r.0 >= k).map(|(k, v)| (*k, v.clone())).collect(),
            _ => s.rows.iter().map(|(k, v)| (*k, v.clone())).collect(),
        };
        Ok(())
    }
}

/// The rowid that a new row asks for, and its values. A row with the text
/// `refused` is refused; column c is hidden and may only be left out.
fn new_row(rowid: Value, a: Value, b: Value, c: Value) -> Result<(Option<i64>, [Value; 2])> {
    if a == Value::Text("refused".into()) {
        return Err(refused("this row is refused"));
    }
    if c != Value::Null {
        return Err(refused("c cannot be set"));
    }
    let rowid = match rowid {
        Value::Null => None,
        Value::Integer(k) => Some(k),
        _ => return Err(refused("a rowid is an integer")),
    };
    Ok((rowid, [a, b]))
}

// (it holds a pointer of the library's, which only the library uses)
#[cfg(feature = "original")]
unsafe impl Send for Table {}

const SCHEMA: &CStr = c"CREATE TABLE x(a, b, c HIDDEN)";

macro_rules! table {
    ([$($unsafe:tt)?], $name:ty, $text:ty, [$($gat:tt)*], [$($lt:tt)*], [$($mutable:tt)*], $read:expr) => {
        $($unsafe)? impl VTab for Table {
            type Aux = Shared;
            type Cursor $($gat)* = Cursor;
            fn connect(_: &mut VTabConnection, aux: Option<&Shared>, _: $name, _: $name, table: $name, args: &[$name]) -> Result<(Cow<'static, CStr>, Self)> {
                let t = Table::new(aux.expect("the store").clone());
                let read: fn($name) -> String = $read;
                t.tell(format!("connect {} {:?}", read(table), args.iter().map(|a| read(a)).collect::<Vec<_>>()));
                if args.iter().any(|a| read(a) == "bad") {
                    return Err(refused("a bad argument"));
                }
                Ok((Cow::Borrowed(SCHEMA), t))
            }
            fn best_index(&self, info: &mut IndexInfo) -> Result<bool> {
                self.plan(info)
            }
            fn open $($lt)* (& $($mutable)* self) -> Result<Cursor> {
                Ok(self.cursor())
            }
        }

        $($unsafe)? impl VTabCursor for Cursor {
            fn filter(&mut self, plan: c_int, text: Option<$text>, args: &Filters<'_>) -> Result<()> {
                let text = text.map_or("none".to_string(), |t| String::from_utf8_lossy(t.as_ref_bytes()).into_owned());
                self.start(plan, &text, args)
            }
            fn next(&mut self) -> Result<()> {
                self.at += 1;
                if self.rows.get(self.at).is_some_and(|r| r.1[0] == Value::Text("stop here".into())) {
                    return Err(refused("the row cannot be read"));
                }
                Ok(())
            }
            fn eof(&self) -> bool {
                self.at >= self.rows.len()
            }
            fn column(&self, ctx: &mut Context, i: c_int) -> Result<()> {
                match self.rows[self.at].1.get(i as usize) {
                    Some(Value::Integer(-7)) => Err(refused("minus seven")),
                    Some(v) => ctx.set_result(v),
                    None => ctx.set_result(&(self.at as i64)),
                }
            }
            fn rowid(&self) -> Result<i64> {
                Ok(self.rows[self.at].0)
            }
        }
    };
}

trait Bytes {
    fn as_ref_bytes(&self) -> &[u8];
}
impl Bytes for &CStr {
    fn as_ref_bytes(&self) -> &[u8] {
        self.to_bytes()
    }
}
impl Bytes for &str {
    fn as_ref_bytes(&self) -> &[u8] {
        self.as_bytes()
    }
}

#[cfg(feature = "original")]
table!([unsafe], &str, &CStr, [<'a>], [<'a>], ['a], |s| s.to_string());
#[cfg(not(feature = "original"))]
table!([], &[u8], &str, [], [], [mut], |s| String::from_utf8_lossy(s).into_owned());

impl CreateVTab for Table {
    const KIND: VTabKind = VTabKind::Default;
    fn destroy(&self) -> Result<()> {
        self.tell("destroy".into());
        Ok(())
    }
}

impl UpdateVTab for Table {
    fn delete(&mut self, rowid: ValueRef<'_>) -> Result<()> {
        self.tell(format!("delete {rowid:?}"));
        self.store.lock().unwrap().rows.remove(&rowid.as_i64()?);
        Ok(())
    }
    fn insert(&mut self, args: &Inserts<'_>) -> Result<i64> {
        self.tell(format!("insert {:?}", args.iter().collect::<Vec<_>>()));
        let (k, v) = new_row(args.get(1)?, args.get(2)?, args.get(3)?, args.get(4)?)?;
        let mut s = self.store.lock().unwrap();
        let k = k.unwrap_or_else(|| s.rows.last_key_value().map_or(1, |r| r.0 + 1));
        if s.rows.contains_key(&k) {
            return Err(Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_ROWID), Some("the rowid is taken".into())));
        }
        s.rows.insert(k, v);
        Ok(k)
    }
    fn update(&mut self, args: &Updates<'_>) -> Result<()> {
        self.tell(format!("update {:?}", args.iter().collect::<Vec<_>>()));
        let old: i64 = args.get(0)?;
        let (k, v) = new_row(args.get(1)?, args.get(2)?, args.get(3)?, Value::Null)?;
        let mut s = self.store.lock().unwrap();
        s.rows.remove(&old);
        s.rows.insert(k.unwrap_or(old), v);
        Ok(())
    }
}

impl TransactionVTab for Table {
    fn begin(&mut self) -> Result<()> {
        self.tell("begin".into());
        let mut s = self.store.lock().unwrap();
        s.before = Some(s.rows.clone());
        Ok(())
    }
    fn sync(&mut self) -> Result<()> {
        self.tell("sync".into());
        if self.store.lock().unwrap().rows.values().any(|v| v[0] == Value::Text("no sync".into())) {
            return Err(refused("this cannot be kept"));
        }
        Ok(())
    }
    fn commit(&mut self) -> Result<()> {
        self.tell("commit".into());
        self.store.lock().unwrap().before = None;
        Ok(())
    }
    fn rollback(&mut self) -> Result<()> {
        self.tell("rollback".into());
        let mut s = self.store.lock().unwrap();
        if let Some(r) = s.before.take() {
            s.rows = r;
        }
        Ok(())
    }
}

pub fn load(c: &Connection) -> Result<Shared> {
    const MODULE: Module<Table> = Module::update_module_with_tx();
    let store = Shared::default();
    c.create_module(c"own", &MODULE, Some(store.clone()))?;
    Ok(store)
}

/// Gives the table `n` rows: a number and a text.
pub fn fill(store: &Shared, n: i64) {
    store.lock().unwrap().rows = (1..=n).map(|i| (i, [Value::Integer(i), Value::Text(format!("name {i}"))])).collect();
}
