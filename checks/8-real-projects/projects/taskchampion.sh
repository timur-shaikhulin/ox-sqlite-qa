# The task store of Taskwarrior; tasks, operations and working set are in SQLite, and so is its local sync server
REPO=GothenburgBitFactory/taskchampion
# (the last commit with rusqlite 0.43; the next one goes to 0.44, whose ToSql differs)
COMMIT=dbf5fa1bc92a9af579b57dde9bf188e6ae953380
ARGS=(-p taskchampion)
# Not the three that connect to servers on the internet to see which certificates are read.
FILTER='not binary(/^(aws|gcp|sync-server)-tls$/)'
# The SQLite library of the check is not built for shared libraries, and no test needs one.
prepare() { sed -i 's/crate-type = \["cdylib", "rlib"\]/crate-type = ["rlib"]/' Cargo.toml; }
OLD_API=1
