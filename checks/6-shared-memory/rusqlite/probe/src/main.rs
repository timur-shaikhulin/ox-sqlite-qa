//! Databases in memory that the connections of a process share: which names
//! are the same database, and whether it is reached by opening and by ATTACH.
//! args: a case `WAY_NAMES`, a folder. Each line: two names; what a connection
//! sees through the second of what another has written through the first.
use rusqlite::{Connection, OpenFlags, Result};

/// `name`, opened or attached to a connection that has its own file.
fn reach(name: &str, attach: bool, d: &str, n: usize) -> Result<(Connection, &'static str)> {
    let flags = OpenFlags::default();
    // (a name with a flag or a VFS that is not part of it)
    let (name, flags, vfs) = match name.split_once(' ') {
        Some((n, "+cache")) => (n, flags | OpenFlags::SQLITE_OPEN_SHARED_CACHE, None),
        Some((n, "+cache+memory")) => (n, flags | OpenFlags::SQLITE_OPEN_SHARED_CACHE | OpenFlags::SQLITE_OPEN_MEMORY, None),
        Some((n, "+memdb")) => (n, flags, Some("memdb")),
        _ => (name, flags, None),
    };
    if attach {
        let c = Connection::open_with_flags(format!("{d}/{n}.db"), flags)?;
        c.execute("ATTACH ?1 AS m", [name])?;
        return Ok((c, "m"));
    }
    let c = match vfs {
        Some(v) => Connection::open_with_flags_and_vfs(name, flags, v)?,
        None => Connection::open_with_flags(name, flags)?,
    };
    Ok((c, "main"))
}

fn see(c: &Connection, db: &str) -> String {
    c.query_row(&format!("SELECT count(*) FROM {db}.t"), [], |r| r.get::<_, i64>(0)).map_or_else(|e| e.to_string(), |n| format!("{n} rows"))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "control_version" {
        let v = |s: &str| Connection::open_in_memory().unwrap().query_row(s, [], |r| r.get::<_, String>(0)).unwrap();
        return println!("{}", v("SELECT sqlite_source_id()"));
    }
    let (way, names) = a[1].split_once('_').unwrap();
    let (first, second) = match way {
        "open" => (false, false),
        "attach" | "beside" => (true, true),
        "opened" => (false, true),
        "attached" => (true, false),
        _ => panic!("no way {way}"),
    };
    // (the system's own VFS by its name: "unix" but for a build of its own)
    let vfs = std::env::var("DEFAULT_VFS").unwrap_or("unix".into());
    let pairs: Vec<(String, String)> = match names {
        "same" => vec![
            ("file:N?mode=memory&cache=shared", ""),
            ("file::memory:?cache=shared", ""),
            ("file:/N?vfs=memdb", ""),
            ("file:/N?vfs=memdb&cache=shared", ""),
        ],
        "order" => vec![("file:N?mode=memory&cache=shared", "file:N?cache=shared&mode=memory"), ("file:N?mode=memory&cache=shared", "file:N?cache=private&mode=ro&mode=memory&cache=shared")],
        "vfs" => vec![("file:N?mode=memory&cache=shared", "file:N?vfs=VFS&mode=memory&cache=shared"), ("file:N?vfs=VFS&mode=memory&cache=shared", "file:N?mode=memory&cache=shared&vfs=VFS")],
        "othervfs" => vec![("file:N?mode=memory&cache=shared", "file:N?vfs=unix-none&mode=memory&cache=shared"), ("file:N?vfs=unix-none&mode=memory&cache=shared", "")],
        "spelled" => vec![("file:xN?mode=memory&cache=shared", "file:%78N?mode=memory&cache=shared"), ("file:N?mode=memory&cache=shared", "file:N?mode=memory&cache=shared&psow=1#f"), ("file:///N?mode=memory&cache=shared", "file:/N?mode=memory&cache=shared"), ("file://localhost/N?mode=memory&cache=shared", "file:/N?mode=memory&cache=shared")],
        "private" => vec![(":memory:", ""), ("file:N?mode=memory", ""), ("file:N?vfs=memdb", ""), ("file:N?mode=memory&cache=shared", "file:n?mode=memory&cache=shared"), ("file:N?mode=memory&cache=shared", "file:N?mode=memory"), ("file:/N?vfs=memdb", "file:/N?mode=memory&cache=shared"), ("file:N1?mode=memory&cache=shared", "file:N2?mode=memory&cache=shared")],
        "flags" => vec![("file:N?mode=memory +cache", ""), ("N +cache+memory", ""), ("file:N?mode=memory&cache=shared", "file:N?mode=memory +cache"), ("/N +memdb", ""), ("/N +memdb", "file:/N?vfs=memdb")],
        "file" => vec![("file:DIR/N.x?cache=shared", ""), ("file:DIR/N.x?cache=shared", "file:DIR/N.x"), ("file:DIR/N.x?cache=shared", "file:DIR/N.x?vfs=VFS&cache=shared")],
        _ => panic!("no names {names}"),
    }
    .into_iter()
    .enumerate()
    .map(|(i, (x, y))| {
        let of = |s: &str| s.replace("DIR", &a[2]).replace("VFS", &vfs).replace('N', &format!("s{i}"));
        (of(x), of(if y.is_empty() { x } else { y }))
    })
    .collect();
    let mut said = Vec::new();
    for (i, (x, y)) in pairs.iter().enumerate() {
        said.push(match (reach(x, first, &a[2], 2 * i), reach(y, second, &a[2], 2 * i + usize::from(way != "beside"))) {
            (Ok((c, m)), Ok((d, o))) => {
                let made = c.execute_batch(&format!("CREATE TABLE {m}.t(x); INSERT INTO {m}.t VALUES(1)"));
                let sees = made.map_or_else(|e| format!("not made: {e}"), |()| see(&d, o));
                // (back, and what is left when who made it is gone)
                let back = d.execute_batch(&format!("INSERT INTO {o}.t VALUES(2)")).map_or_else(|_| "-".into(), |()| see(&c, m));
                drop(c);
                format!("{sees}, {back}, {}", see(&d, o))
            }
            (x, y) => format!("{:?} {:?}", x.err().map(|e| e.to_string()), y.err().map(|e| e.to_string())),
        });
    }
    println!("{}", said.join(" | ").replace(&a[2], "DIR"));
}
