BASE=ldk-node
. "$here/projects/ldk-node.sh"
ARGS+=(--cargo-profile release)
THREADS=1
