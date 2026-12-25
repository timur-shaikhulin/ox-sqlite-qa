# File locks on Linux since oxlift 0.2.23

Since 0.2.23 ox-sqlite locks files on Linux with what Rust's standard library has, which SQLite's own library does not see. A link in the place of `app.db-journal` keeps programs with that library out while a database is in use, and ox-sqlite's own journal is `app.db-journal-ox`. This check asks what that does to data and to other programs: after a kill, in several processes, beside SQLite's own shell, and where files get other names.

- `probe/src/main.rs`: one case for each run of the program, with a comment that says what happens in it.
- `cases.sh OUT CASE...`: builds the probe with rusqlite over SQLite's C code and with ox-rusqlite, runs each case twice with both and compares.
- `run.sh`: the check in CI. `SHARDS` has its groups of cases.
- `repro.sh CASE...` and `repro/`: the cases of each issue; they fail while the bug is there.

The shard `wal` came with a second look at the same locks: in `other-closes-wal` SQLite's shell has a WAL database open when this program opens it with `vfs=unix`, and closes it before this program commits; in `other-closes-wal-while-waiting` the first read waits for that. Not kept: a child made by `fork` that goes on with its copy of a connection; SQLite forbids that to its programs.

Expected and not a finding: another program is refused while this one has the file, and after a kill ("Other SQLite programs on Linux" in ox-sqlite's `docs/ox-rusqlite.md`).
