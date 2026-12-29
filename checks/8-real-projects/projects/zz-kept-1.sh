BASE=ai-memory
. "$here/projects/ai-memory.sh"
FILTER='test(/^integration::admin/)'
ROUNDS=20
# The harness deletes the database's folder before the writer thread has ended; here it is never deleted.
prepare() {
  cd crates/ai-memory-mcp/tests/suite
  sed -i 's/^    _tmp: TempDir,$/    _tmp: std::mem::ManuallyDrop<TempDir>,/; s/^        _tmp: tmp,$/        _tmp: std::mem::ManuallyDrop::new(tmp),/' admin_metrics.rs admin_pending_writes_session.rs
  grep -n '_tmp: ' admin_metrics.rs admin_pending_writes_session.rs
  test "$(grep -c ManuallyDrop admin_metrics.rs)$(grep -c ManuallyDrop admin_pending_writes_session.rs)" = 22
}
