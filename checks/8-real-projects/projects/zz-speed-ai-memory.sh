BASE=ai-memory
. "$here/projects/ai-memory.sh"
ARGS+=(--cargo-profile release)
THREADS=1
FILTER='test(/self_service_keys::|admin_move::|page_window_backfill_keeps/)'
