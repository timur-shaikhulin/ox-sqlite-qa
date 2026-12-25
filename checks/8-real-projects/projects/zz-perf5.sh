BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
ROUNDS=1
FILTER='test(/::paged_root_reads_match_the_full_root_query$/)'
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=0 CFLAGS=-fno-omit-frame-pointer "RUSTFLAGS=-C force-frame-pointers=yes")
PERF=paged_root_reads_match_the_full_root_query
