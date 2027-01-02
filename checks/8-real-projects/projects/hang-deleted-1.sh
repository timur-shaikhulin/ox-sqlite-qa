# Scratch: one test of ai-memory as 16 copies, many rounds. Does it hang, and is it the deleted folder?
. "$here/projects/ai-memory.sh"
ARGS=(-p ai-memory-mcp --ignore-default-filter)
FILTER='test(/sustained_copy_/)'
THREADS=8
ROUNDS=25
TIMEOUT=200
prepare() {
  python3 -I -c '
import re
p="crates/ai-memory-mcp/tests/suite/stress_autoscope.rs"
t=open(p).read()
a="#[tokio::test(flavor = \"multi_thread\", worker_threads = 4)]\n"
n="async fn sustained_per_session_isolation_holds_under_continuous_traffic()"
assert t.count(a+n)==1
t=t.replace(a+n,"async fn sustained_body()")
t+="".join("\n"+a+"async fn sustained_copy_%02d() { sustained_body().await }\n"%i for i in range(16))
open(p,"w").write(t)'
}
