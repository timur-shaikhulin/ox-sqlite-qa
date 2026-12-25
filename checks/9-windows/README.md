# ox-rusqlite on a real Windows

The other checks run on Linux. This one runs on a Windows runner (`RUNNER`), every night and on a manual run (`NIGHTLY`), and compares ox-rusqlite with rusqlite 0.43.0 over SQLite's C, which uses its usual Windows VFS `win32`.

Both are the same version of SQLite. rusqlite's `bundled` brings another one, so `run.sh` puts the source of the version that ox-sqlite translates (`ci/versions.env`) into the crate `libsqlite3-sys` 0.40.0 before it builds. It asks both engines for `sqlite_version()` and stops if they differ.

## Parts

- `probe/`: one program, built with each engine. `probe CASE DIR WRITER READER` prints what the engine did, the same lines at every run. A case that needs other processes starts `probe serve FILE`, of the engine that `run.sh` names.
- `run.sh`: builds the programs, runs the cases of its shard with both engines, compares and judges.
- `expected.tsv`: what is known to differ.
- `own-zone.ps1`: sets a time zone that has no name.

| shard | what it asks |
|---|---|
| `files` | everyday use in one process, a file made by one engine and used by the other, long paths (#182), names (#183), what others may do with an open file (#184) |
| `memory` | statements that need much memory in one call (#177), alone and with 7 other databases open |
| `crash` | a process killed in the commit over attached files (#180) and in a large transaction |
| `processes` | several processes at one file |
| `zone` | local time (#185). It changes the time zone of the runner and sets it back |

A case is `NAME` or `NAME.WRITER-READER`, where the two are `c`, `ox` (ox-rusqlite as it is by default), `unix` (its file opened with `?vfs=unix`) or `shared` (that and the feature `byte_range_locks`). Without them it is `ox` alone. It is always compared with the same case with `c` in every place, which is also the control: if C is wrong, the check fails as `HARNESS`.

## Judging

`expected.tsv` has the columns case, issue, state, reason, and a pattern (`grep -E`). A case that differs passes only if its state is `open` or `accepted` and every line that only ox-sqlite printed fits the pattern, so that another fault is not taken for the known one.

| state | SAME | DIFF |
|---|---|---|
| `open`: a bug that is not fixed yet | passes, prints `MAY BE FIXED: #N CASE` | passes |
| `fixed` | passes | fails, `IS BACK: #N CASE` |
| `accepted`: has to differ, or is documented | passes | passes |
| not in the file | passes | fails, `NEW` |

What would fail is run once more; the table says so if the second try was good. When an issue is closed as fixed, change its cases from `open` to `fixed`, and the pattern to `-`.

## What the known differences say

- **Memory (#177).** ox-sqlite gives a database on Windows 64 to 512 MiB to begin with, less the more databases are open, and more only between two calls. Alone on this runner a database begins with enough for all statements here, `VACUUM` with `temp_store=memory` included, which failed under Wine. Beside 7 others the first try fails, as ox-sqlite's README says, and the second works. A second try that fails too is not accepted.
- **Processes.** By default a process that can write keeps the others away from the file for as long as it has it open. They get "database is locked", other SQLite programs "disk I/O error" (266), already when they open it. With `vfs=unix` processes share a file that is not in WAL mode, and with `byte_range_locks` too they share it with SQLite's C, just as C does. A file in WAL mode is not shared in any of these ways.
- **An open file that is renamed, deleted or replaced (#184).** Commits after it fail, except in WAL mode: there they say ok, though no file has that name any more, or another file has it.

## Not in here

- #181 (slower with each open file) is a known limitation of speed, closed.
- Of #182, the paths of 416 and 618 ASCII characters: SQLite's C does not open them on a real Windows either ("unable to open database file"; the limit is 260 characters). `path_ascii` has 250 characters and works with both.
