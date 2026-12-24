# Real projects' own tests

Runs the tests of popular open-source programs and libraries twice: with SQLite's C code and with ox-sqlite in its place. How it works is described in `run.sh` and in `references/checks/real-projects.md` of the QA skill.

- `projects/NAME.sh`: one project, pinned to a commit. `SHARDS` lists those that run, each on its own runner.
- `standin.py`: makes the crate that takes rusqlite's place.
- `compare.py`: compares the results test by test.
