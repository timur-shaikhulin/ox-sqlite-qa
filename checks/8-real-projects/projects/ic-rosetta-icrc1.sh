# The Internet Computer's Rosetta node for ICRC-1 tokens; its copy of the ledger's blocks and balances is in SQLite
REPO=dfinity/ic
COMMIT=d068ce09863ba096a10d2adde01d6205cb68e13d
TOOLCHAIN=1.100.1
# (the programs in tests/ need the replica and canisters built by Bazel)
ARGS=(-p ic-icrc-rosetta --lib)
# (the other unit tests open no database)
FILTER='test(/^(common::storage|data_api|ledger_blocks_synchronization)::/)'
TIMEOUT=300
# The tests make a blockchain of random length: the same one for both engines, or their times say nothing.
ENVIRONMENT=(PROPTEST_RNG_SEED=20261224)
