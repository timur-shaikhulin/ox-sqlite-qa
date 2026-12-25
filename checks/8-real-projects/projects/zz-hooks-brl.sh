BASE=ai-memory
. "$here/projects/ai-memory.sh"
ARGS=(-p ai-memory-hooks --cargo-profile release)
FILTER='test(/^router::tests::a/) or test(/^router::tests::handle_hook/)'
THREADS=1
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=0 CFLAGS=-fno-omit-frame-pointer "RUSTFLAGS=-C force-frame-pointers=yes")
PERF=assistant_capture_round_trips_when_both_opt_ins_on
OX_FEATURES=byte_range_locks
