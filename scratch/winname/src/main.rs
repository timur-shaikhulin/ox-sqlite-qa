//! How a real Windows answers for a name with a slash before the drive, and
//! what SQLite's own file layer makes of the answer.
use libsqlite3_sys as ffi;
use std::ffi::CString;

fn main() {
    let dir = std::env::current_dir().unwrap().join("d");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("there"), "x").unwrap();
    let d = dir.to_str().unwrap().replace('\\', "/"); // C:/.../d
    let (drive, rest) = d.split_at(2);
    let forms = [
        ("drive first", format!("{drive}{rest}")),
        ("slash, drive", format!("/{drive}{rest}")),
        ("drive, two slashes", format!("{drive}/{rest}")),
        ("drive, backslash and slash", format!("{drive}\\{rest}")),
    ];
    let vfs = unsafe { ffi::sqlite3_vfs_find(std::ptr::null()) };
    let name = unsafe { std::ffi::CStr::from_ptr((*vfs).zName) };
    println!("SQLite {} vfs {name:?}", unsafe { std::ffi::CStr::from_ptr(ffi::sqlite3_libversion()) }.to_str().unwrap());
    for (what, f) in &forms {
        for file in ["there", "missing", "nofolder/x"] {
            let p = format!("{f}/{file}");
            let m = std::fs::metadata(&p).map(|_| "found").map_err(|e| e.raw_os_error());
            let o = std::fs::File::open(&p).map(|_| "opened").map_err(|e| e.raw_os_error());
            let c = CString::new(p.clone()).unwrap();
            let (mut res, mut full) = (-1, vec![0 as std::os::raw::c_char; 2000]);
            let rc = unsafe { (*vfs).xAccess.unwrap()(vfs, c.as_ptr(), ffi::SQLITE_ACCESS_EXISTS, &mut res) };
            let rf = unsafe { (*vfs).xFullPathname.unwrap()(vfs, c.as_ptr(), 2000, full.as_mut_ptr()) };
            let full = unsafe { std::ffi::CStr::from_ptr(full.as_ptr()) }.to_string_lossy().replace(&d.replace('/', "\\"), "<d>").replace(&d, "<d>");
            println!("{what:28} {file:11} metadata={m:?} open={o:?} xAccess: rc={rc} exists={res} xFullPathname: rc={rf} {full}");
        }
    }
}
