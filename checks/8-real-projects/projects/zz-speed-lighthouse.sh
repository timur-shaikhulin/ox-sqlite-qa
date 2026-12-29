BASE=lighthouse
. "$here/projects/lighthouse.sh"
ARGS+=(--cargo-profile release)
THREADS=1
