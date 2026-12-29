BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
THREADS=1
FILTER="($FILTER) and not test(/crash/)"
