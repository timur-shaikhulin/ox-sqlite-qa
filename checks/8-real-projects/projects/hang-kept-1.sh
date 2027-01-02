# Scratch: the same, but the database's folder is never deleted
. "$here/projects/hang-deleted-1.sh"
eval "$(declare -f prepare | sed '1s/prepare/prepare_copies/')"
eval "prepare() { $(declare -f prepare_copies); prepare_copies
  sed -i 's/_tmp: TempDir,/_tmp: std::mem::ManuallyDrop<TempDir>,/; s/_tmp: tmp,/_tmp: std::mem::ManuallyDrop::new(tmp),/' crates/ai-memory-mcp/tests/suite/stress_autoscope.rs
  test \"\$(grep -c 'ManuallyDrop' crates/ai-memory-mcp/tests/suite/stress_autoscope.rs)\" = 2
}"
