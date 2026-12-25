BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
ROUNDS=1
FILTER='test(/::oversized_trace_is_dropped_and_following_normal_spans_are_archived$/)'
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=0 CFLAGS=-fno-omit-frame-pointer "RUSTFLAGS=-C force-frame-pointers=yes")
PERF=oversized_trace_is_dropped_and_following_normal_spans_are_archived
