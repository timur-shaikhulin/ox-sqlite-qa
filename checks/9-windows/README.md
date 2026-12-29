# ox-rusqlite on a real Windows

The other checks run on Linux. This one runs on a Windows runner (`RUNNER`), every night and on a manual run (`NIGHTLY`), and compares ox-rusqlite with rusqlite 0.43.0 over SQLite's C, which uses its usual Windows VFS `win32`.

Both are the same version of SQLite. rusqlite's `bundled` brings another one, so `run.sh` puts the source of the version that ox-sqlite translates (`ci/versions.env`) into the crate `libsqlite3-sys` 0.40.0 before it builds. It asks both engines for `sqlite_version()` and stops if they differ.

## Parts

- `probe/`: one program, built with each engine. `probe CASE DIR WRITER READER` prints what the engine did, the same lines at every run. A case that needs other processes starts `probe serve FILE`, of the engine that `run.sh` names.
- `run.sh`: builds the programs, runs the cases of its shard with both engines, compares and judges.
- `expected.tsv`: which cases differ or did, and why. `known/CASE`: what ox-sqlite prints in a known difference.
- `own-zone.ps1`: sets a time zone that has no name.

| shard | what it asks |
|---|---|
| `files` | everyday use in one process, a file made by one engine and used by the other, long paths (#182), names (#183), what others may do with an open file (#184) |
| `memory` | statements that need much memory in one call (#177), alone and with 7 other databases open |
| `crash` | a process killed in the commit over attached files (#180) and in a large transaction |
| `processes` | several processes at one file |
| `zone` | local time (#185). It changes the time zone of the runner and sets it back |

A case is `NAME` or `NAME.WRITER-READER`, where the two are `c`, `ox` (ox-rusqlite as it is by default), `unix` (its file opened with `?vfs=unix`), `locks` (the feature `byte_range_locks`) or `shared` (both). Without them it is `ox` alone. It is always compared with the same case with `c` in every place, which is also the control: if C is wrong, the check fails as `HARNESS`.

## Judging

`expected.tsv` has the columns case, issue, state and reason. A known difference passes only if ox-sqlite prints exactly what `known/CASE` has, so that another fault is not taken for it.

| state | SAME | DIFF |
|---|---|---|
| `open`: a bug that is not fixed yet | passes, prints `MAY BE FIXED: #N CASE` | passes |
| `fixed` | passes | fails, `IS BACK: #N CASE` |
| `accepted`: has to differ, or is documented; the reason quotes the document | passes | passes |
| `undecided`: differs, no document says so, and the owner has not decided yet | passes | passes |
| not in the file | passes | fails, `NEW` |

Only a `fixed` case that differs is run once more; the table says so if the second try was good. There is no second try for the cases of `crash`, which have 5 or 15 rounds of their own, for damage (`WRONG`, `malformed`, a program that ends badly), or for anything else: one bad time is enough there.

When an issue is closed as fixed, change its cases from `open` to `fixed` and delete their files in `known/`. When it is accepted as a known limitation, change those that differ to `accepted`.

## What the known differences say

- **Memory (#177).** ox-sqlite gives a database on Windows 64 to 512 MiB to begin with, less the more databases are open, and more only between two calls. Beside 7 others the first try of every statement fails, as ox-sqlite's `docs/limitations.md` says, and the second works: a known limitation. `VACUUM` with `temp_store=memory` failing at every try was seen under Wine and never on a real Windows, so `memory_vacuum` has to be the same.
- **Long paths (#182).** The limit is about bytes: a short path with Japanese letters works, and one of 170 characters and 480 bytes. One of 189 characters and 537 bytes does not. A known limitation.
- **Processes.** By default a process that can write keeps the others away from the file for as long as it has it open. They get "database is locked", other SQLite programs "disk I/O error" (266), already when they open it. That is documented. With `vfs=unix` and `byte_range_locks` together, processes share a file that is not in WAL mode just as with C, and with C.
- **Processes, not documented** (`undecided`):
  - `byte_range_locks` alone lets no second process in while the first only has the file open. It only lets others copy the file.
  - With `vfs=unix` alone nobody reads beside a process that has begun to write.
  - In WAL mode nobody reads beside a writer, with both options too.

## Repaired in oxlift 0.2.30

- **The crash in a commit over attached files (#180).** Before, SQLite's C could not open the files that ox-sqlite left, until ox-sqlite had opened them ("refused" in the output). Half a transaction (`WRONG`) was never seen. While the super-journal exists the process is killed 3 times each when 1, 2, 3, 4 and all 5 journals name it; the log says how many did.
- **Names (#183)**, and **zones without a name (#185)**.
- **An open file that is renamed, deleted or replaced (#184).** Windows refuses that now, as with SQLite's C. Before, commits after it failed, and in WAL mode they said ok, though no file had that name any more, or another file had it.

## Not in here

- #181 (slower with each open file) is a known limitation of speed, closed.
- Of #182, the paths of 416 and 618 ASCII characters: SQLite's C does not open them on a real Windows either ("unable to open database file"; the limit is 260 characters). `path_ascii` has 250 characters and works with both.
