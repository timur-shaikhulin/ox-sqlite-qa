# ox-sqlite-qa

An attacking agent for Google Antigravity that hunts for behavior differences between ox-sqlite and the original SQLite, and files each one as an issue in this repository, ranked by how likely real users are to hit it.

## Contents

| Path | What it is |
|---|---|
| `.agents/skills/ox-sqlite-attack/SKILL.md` | The tester's role, rules, scenario sources and scoring |
| `.agents/skills/ox-sqlite-attack/scripts/diff_run.sh` | Runs one SQL scenario on both shells and compares output, errors, exit code, file bytes and time |
| `.agents/skills/ox-sqlite-attack/references/issue-template.md` | Body of each bug issue: minimal repro, expected, actual |
| `.agents/workflows/attack-ox-sqlite.md` | The `/attack-ox-sqlite` slash command: one attack session |

## Setup

1. Copy `.agents/` into the root of the Antigravity workspace (or open this repo as the workspace). Do not add `.agents/` to `.gitignore`.
2. Build two `sqlite3` shells of the same SQLite version, with the compile options of rusqlite's `bundled` build:
   - the original, from the C sources;
   - the same `shell.c` linked against ox-sqlite through its C interface.
3. Export their paths:

   ```sh
   export ORIG_SQLITE3=/path/to/original/sqlite3
   export OX_SQLITE3=/path/to/ox/sqlite3
   ```

4. Sign in the `gh` CLI with access to this repository (`gh auth login`, then `gh auth status`).
5. Check the harness: `echo 'select 1;' > /tmp/s.sql && .agents/skills/ox-sqlite-attack/scripts/diff_run.sh /tmp/s.sql` should print `SAME`.
6. Run `/attack-ox-sqlite` in Antigravity. Each bug becomes an issue labelled `bug`, `likelihood:high|medium|low` and a category; `coverage.md` records what each session covered.

## Harness exit codes

`0` same, `1` different, `2` harness error, `3` flaky (the original disagrees with itself).

## Labels

- `likelihood:high` (score 18–27), `likelihood:medium` (8–17), `likelihood:low` (1–7): how likely real users are to hit the bug.
- `wrong-result`, `error-differs`, `crash`, `file-differs`, `performance`: what kind of difference.
