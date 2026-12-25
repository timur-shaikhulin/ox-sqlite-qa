BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
FILTER="($FILTER) and not test(/crash/)"
