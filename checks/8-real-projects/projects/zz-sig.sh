BASE=stacks-core
. "$here/projects/stacks-core.sh"
ARGS=(-p stacks-signer --lib --cargo-profile release)
FILTER='test(/^signerdb::/)'
THREADS=1
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CFLAGS=-fno-omit-frame-pointer "RUSTFLAGS=-C force-frame-pointers=yes")
PERF=test_burn_block_timestamps_are_limited_per_signer
