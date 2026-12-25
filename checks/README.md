One folder per check that needs more than the standard suite: checks/NAME/run.sh, run by CI when a pull request touches the folder. A file named NIGHTLY beside it makes it run every night, on a manual run and on every push to main too; with the line `not on push` in it, not on pushes.

A heavy check can be split over runners: `checks/NAME/SHARDS` lists the parts, one name per line. Each part runs `run.sh` on a runner of its own, with its name in `SHARD`, and should use every core of it. A part that leaves no result counts as failed.

A check that needs Windows has a file `RUNNER` with the runner's name (`windows-2022`, `windows-2025` or `windows-latest`), and a file SHARDS. It runs in Git Bash, with ox-sqlite in `build/ox-src` and without the two shells: it builds its own programs.
