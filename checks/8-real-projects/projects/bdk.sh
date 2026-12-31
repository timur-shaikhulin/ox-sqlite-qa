# The Bitcoin Dev Kit's chain library; keeps transaction graphs, script indexes and chain checkpoints in SQLite
REPO=bitcoindevkit/bdk
COMMIT=bf6090853b0e90b3c002ddb6e31177e54eb57a28
ARGS=(-p bdk_chain --features rusqlite --lib --test test_rusqlite_impl)
# (the crate's other tests open no database)
FILTER='test(/rusqlite_impl::/) or binary(test_rusqlite_impl)'
# (these tests start no bitcoind and no electrs, which the test helper's build would download)
ENVIRONMENT=(BITCOIND_SKIP_DOWNLOAD=1 ELECTRSD_SKIP_DOWNLOAD=1)
OLD_API=1
