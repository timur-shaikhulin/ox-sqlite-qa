BASE=anki
. "$here/projects/anki.sh"
ARGS+=(--cargo-profile release)
THREADS=1
FILTER='test(/reimport_with_merge_enabled|rejected_schema_leaves/)'
