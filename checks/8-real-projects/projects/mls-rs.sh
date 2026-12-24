# The SQLite storage of an MLS (group messaging) library: group states, key packages, secrets
REPO=awslabs/mls-rs
COMMIT=133649282efcca5f81f2a7c145b10762a8873fac
# (without the default feature, SQLCipher, and its five tests of encrypted files)
ARGS=(-p mls-rs-provider-sqlite --no-default-features --features sqlite-bundled)
