BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
ROUNDS=1
FILTER='test(/::long_backlog_is_progress_not_degradation$/)'
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=0 CFLAGS=-fno-omit-frame-pointer "RUSTFLAGS=-C force-frame-pointers=yes")
PERF=long_backlog_is_progress_not_degradation
