BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
FILTER="($FILTER) and not test(/crash/)"
OX_FEATURES=byte_range_locks
