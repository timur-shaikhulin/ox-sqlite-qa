BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
ROUNDS=1
FILTER='test(/::retention_with_nothing_expired_keeps_freed_pages$/)'
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=0 CFLAGS=-fno-omit-frame-pointer "RUSTFLAGS=-C force-frame-pointers=yes")
PERF=retention_with_nothing_expired_keeps_freed_pages
