# Scratch: two versions of ox-sqlite in turn on one machine, one test of ai-memory as 16 copies, the folder
# deleted. Each run writes down its operations, the hooks still being worked on at its end, and how long it took to end.
. "$here/projects/ai-memory.sh"
ARGS=(-p ai-memory-mcp --ignore-default-filter)
FILTER='test(/sustained_copy_/)'
THREADS=8
TIMEOUT=300
ROUNDS=30
ENVIRONMENT=(BACKLOG=0)   # more hooks at the end until so many are being worked on
prepare() {
  python3 -I -c '
p="crates/ai-memory-mcp/tests/suite/stress_autoscope.rs"
t=open(p).read()
def r(a,b):
    global t
    assert t.count(a)==1, a
    t=t.replace(a,b)
r("#[tokio::test(flavor = \"multi_thread\", worker_threads = 4)]\nasync fn sustained_per_session_isolation_holds_under_continuous_traffic()","async fn sustained_body()")
r("""            ingest_semaphore: Arc::new(tokio::sync::Semaphore::new(
                DEFAULT_HOOK_INGEST_MAX_IN_FLIGHT,
            )),
""","""            ingest_semaphore: {
                let s = Arc::new(tokio::sync::Semaphore::new(DEFAULT_HOOK_INGEST_MAX_IN_FLIGHT));
                let _ = QA_HOOKS.set(s.clone());
                s
            },
""")
r("    println!(\"sustained stress: {total_ops}","""    let working = || DEFAULT_HOOK_INGEST_MAX_IN_FLIGHT - QA_HOOKS.get().expect("set").available_permits();
    let before = working();
    let want: usize = std::env::var("BACKLOG").expect("BACKLOG").parse().expect("a number");
    let (mut fired, mut refused) = (0_usize, 0_usize);
    while working() < want && fired < 3000 && refused < 50 {
        let i = fired % SESSIONS + 1;
        let resp = h.router.clone().oneshot(hook_request(None, &format!("sustained-sess-{i}"), i)).await.expect("hook");
        fired += 1;
        if resp.status() != StatusCode::ACCEPTED {
            refused += 1;
        }
    }
    let note = format!("{total_ops} {before} {fired} {refused} {}", working());
    *QA_NOTE.lock().expect("note") = Some((note, std::time::Instant::now()));
    println!("sustained stress: {total_ops}""")
t+="""
static QA_HOOKS: std::sync::OnceLock<Arc<tokio::sync::Semaphore>> = std::sync::OnceLock::new();
static QA_NOTE: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);

fn sustained_copy() {
    // (what tokio::test makes, but the time until the runtime has ended is measured)
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().expect("runtime");
    rt.block_on(sustained_body());
    drop(rt);
    let (note, end) = QA_NOTE.lock().expect("note").take().expect("a note");
    let exe = std::env::current_exe().expect("exe");
    let version = if exe.to_string_lossy().contains("target-orig") { "0.2.2" } else { "0.2.3" };
    let line = format!("RUN {version} {note} {:.2}\\n", end.elapsed().as_secs_f64());
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/qa-backlog.txt").expect("log");
    std::io::Write::write_all(&mut f, line.as_bytes()).expect("log");
}
"""
t+="".join("\n#[test]\nfn sustained_copy_%02d() {\n    sustained_copy()\n}\n"%i for i in range(16))
open(p,"w").write(t)'
}
