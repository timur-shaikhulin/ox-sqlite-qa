BASE=ai-memory
. "$here/projects/ai-memory.sh"
FILTER='test(=integration::admin_metrics::metrics_are_root_only_on_a_multi_user_server) or test(=integration::admin_pending_writes_session::non_root_session_cannot_decide_a_pending_write)'
ROUNDS=100
