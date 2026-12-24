**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `bc9fc3ebf7ff60e7f4f844628fda6d49f763974a` (oxlift 0.2.23; the projects' tests ran at `2f9958c`, where only documentation differs, and with 0.2.22 at `91e53cd`)
**Found by check:** 8 real projects (tests of tgrep, agent-of-empires and reedline)
**Refuted by a fresh agent:** attempted and failed (compared all logs, read the three projects' sources at the failing lines, `posix.rs`, the docs and the issues); it corrected what the projects do, and the likelihood

## Minimal reproduction

Linux, all defaults. A program has a database open, without a transaction, and copies the folder it is in:

```rust
fs::create_dir("data").unwrap();
let db = Connection::open("data/app.db").unwrap();
db.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES (1)").unwrap();
fs::create_dir("copy").unwrap();
for e in fs::read_dir("data").unwrap() {
    let e = e.unwrap();
    fs::copy(e.path(), Path::new("copy").join(e.file_name())).unwrap();
}
```

With ox-sqlite `fs::copy` fails at `app.db-journal`. The output below is that of the longer program kept as `checks/8-real-projects/repro/copy-folder-in-use.sh`, which does it in the journal modes `delete` and `wal`, file by file and with subfolders.

## Expected (original SQLite)

```
journal_mode=delete, the database is open, no transaction:
  delete/app.db: regular file: true, fs::copy: copied
  the folder with all in it: copied
journal_mode=wal, the database is open, no transaction:
  wal/app.db: regular file: true, fs::copy: copied
  wal/app.db-shm: regular file: true, fs::copy: copied
  wal/app.db-wal: regular file: true, fs::copy: copied
  the folder with all in it: copied
```

## Actual (ox-sqlite)

```
journal_mode=delete, the database is open, no transaction:
  delete/app.db: regular file: true, fs::copy: copied
  delete/app.db-journal: regular file: false, fs::copy: the source path is neither a regular file nor a symlink to a regular file
  the folder with all in it: a folder in a folder in a folder ...
journal_mode=wal, the database is open, no transaction:
  wal/app.db: regular file: true, fs::copy: copied
  wal/app.db-journal: regular file: false, fs::copy: the source path is neither a regular file nor a symlink to a regular file
  wal/app.db-shm: regular file: true, fs::copy: copied
  wal/app.db-wal: regular file: true, fs::copy: copied
  the folder with all in it: a folder in a folder in a folder ...
```

The link `app.db-journal` points to `././.`, the folder it is in. So code that follows links and does not look for circles finds the folder in itself again and again (the repro stops at the fifth level); a plain `fs::copy` of each file fails at once. Tools that keep links as links (`cp -a`, `rsync -a`, `tar`) are not affected.

## Why a user would hit this

Tests of three of the projects that check 8 runs fail because of the link:

- **tgrep** (code search): it checks that its catalog's files, `-journal` among them, are regular files and no links before it uses them, and refuses the catalog: "… requires a regular file". 258 of its 324 tests differ. 67 of these differed with 0.2.22 already (66 with "database is locked", the documented limit of one process per file), so 191 are new.
- **agent-of-empires**: before it reads another program's database it checks the files beside it, and refuses the link (3 tests: "must not be redirected by symlinks", "native SQLite journal is not an admissible source"). In 2 more tests the test's own code reads the files of the folder: "Is a directory".
- **reedline** (1 test): the test itself, not the program, copies the files of an open history, to imitate a crash.

None of these but the 67 differed with 0.2.22, and with the feature `byte_range_locks` it is so again (run 51676546183).

Backups of a data folder made by the program itself, or by a tool that follows links, meet the same. docs/ox-rusqlite.md describes the link and what it does to other SQLite programs, but not this. If the link stays as it is, a sentence there would help: a program that copies or checks the files beside its open database needs `byte_range_locks`.

## Suspected area

The design of `foreign` in `crates/ox-sqlite/src/crt/posix.rs`: a link to a folder in the place of the journal, for an ordinary connection from its first use of the file until the last one is closed.
