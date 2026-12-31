# An identity management server; its whole entry database, indexes and replication state are in SQLite, and so is the cache of its Unix client
REPO=kanidm/kanidm
COMMIT=41018fad2b2d2c00177d61dda3280fae23e5055f
# (.cargo/config.toml links with clang and lld)
APT="clang lld cmake pkg-config libudev-dev libssl-dev libpam0g-dev libsystemd-dev"
# The server's library and the Unix client's cache, unit tests. Not the tests
# of a running server (kanidmd_testkit, resolver_common/tests): each process
# would look for a free port from 18080 on, and they would take each other's.
ARGS=(-p kanidmd_lib -p sparkle_resolver_common --lib)
ARRAY=by-reference
