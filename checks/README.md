One folder per check that needs more than the standard suite: checks/NAME/run.sh, run by CI when a pull request touches the folder. A file named NIGHTLY beside it makes it run every night too.

A heavy check can be split over runners: `checks/NAME/SHARDS` lists the parts, one name per line. Each part runs `run.sh` on a runner of its own, with its name in `SHARD`, and should use every core of it. A part that leaves no result counts as failed.
