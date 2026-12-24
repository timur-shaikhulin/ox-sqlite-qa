# As tgrep, but ox-sqlite is built with its feature for SQLite's own file locks on Linux, without the link in the place of the journal
. "$here/projects/tgrep.sh"
OX_FEATURES=byte_range_locks
BASE=tgrep
