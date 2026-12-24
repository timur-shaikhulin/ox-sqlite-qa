# The Cashu Development Kit (ecash wallet and mint); wallet, mint and signatory databases are in SQLite
REPO=cashubtc/cdk
# (the last commit with rusqlite: the next one replaces it by sqlite-thin, a binding of its own)
COMMIT=8460c0316a1b2f5a5c09ef658f034ba99538f23c
TOOLCHAIN=1.100.1
APT="protobuf-compiler libprotobuf-dev"
# The databases, the on-chain wallet (BDK's store), and the wallet and mint, whose tests run over SQLite
ARGS=(-p cdk-sqlite -p cdk-bdk -p cdk-signatory -p cdk --features "cdk/nwc cdk/npubcash" --lib)
TIMEOUT=120
