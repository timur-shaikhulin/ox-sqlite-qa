BASE=ai-memory
. "$here/projects/ai-memory.sh"
FILTER='test(=integration::admin_metrics::metrics_are_root_only_on_a_multi_user_server) or test(=integration::admin_pending_writes_session::non_root_session_cannot_decide_a_pending_write)'
ROUNDS=100
# The harness deletes the database's folder before the writer thread has ended; here it is never deleted.
prepare() {
  cd crates/ai-memory-mcp/tests/suite
  sed -i 's/^    _tmp: TempDir,$/    _tmp: std::mem::ManuallyDrop<TempDir>,/; s/^        _tmp: tmp,$/        _tmp: std::mem::ManuallyDrop::new(tmp),/' admin_metrics.rs admin_pending_writes_session.rs
  grep -n '_tmp: ' admin_metrics.rs admin_pending_writes_session.rs
  test "$(grep -c ManuallyDrop admin_metrics.rs)$(grep -c ManuallyDrop admin_pending_writes_session.rs)" = 22
}
