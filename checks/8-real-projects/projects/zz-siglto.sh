BASE=stacks-core
. "$here/projects/stacks-core.sh"
ARGS=(-p stacks-signer --lib --cargo-profile release)
FILTER='test(/^signerdb::/)'
THREADS=1
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1)
