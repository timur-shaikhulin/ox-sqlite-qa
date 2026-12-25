# scratch: iii's archive, release
BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
OX_FEATURES=byte_range_locks
