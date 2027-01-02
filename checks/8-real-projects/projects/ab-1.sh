# Scratch: two versions of ox-sqlite in turn on one machine, one test of ai-memory as 16 copies, the folder deleted
. "$here/projects/ai-memory.sh"
ARGS=(-p ai-memory-mcp --ignore-default-filter)
FILTER='test(/sustained_copy_/)'
THREADS=8
TIMEOUT=200
ROUNDS=40
ENVIRONMENT=(MORE_HOOKS=0)
prepare() {
  python3 -I -c '
import os
p="crates/ai-memory-mcp/tests/suite/stress_autoscope.rs"
t=open(p).read()
a="#[tokio::test(flavor = \"multi_thread\", worker_threads = 4)]\n"
n="async fn sustained_per_session_isolation_holds_under_continuous_traffic()"
e="    println!(\"sustained stress: {total_ops}"
assert t.count(a+n)==1 and t.count(e)==1
t=t.replace(a+n,"async fn sustained_body()")
more=int(os.environ["MORE_HOOKS"])
if more:
    t=t.replace(e,"    for i in 0..%d_usize { let _ = h.router.clone().oneshot(hook_request(None, &format!(\"sustained-sess-{}\", i %% SESSIONS + 1), i %% SESSIONS + 1)).await; }\n"%more+e)
t+="".join("\n"+a+"async fn sustained_copy_%02d() { sustained_body().await }\n"%i for i in range(16))
open(p,"w").write(t)
print("MORE_HOOKS", more)'
}
