# An Ethereum consensus client; its slashing protection database (what a validator has signed) is in SQLite
REPO=sigp/lighthouse
COMMIT=57c2abc13078bf949e4d19df6178a644b064c32c
# (.cargo/config.toml names clang++ as the C++ compiler)
APT="clang make"
ARGS=(-p slashing_protection)
TIMEOUT=120
# tests/interop.rs would fetch the standard test vectors with make in each round
prepare() { make -C validator_client/slashing_protection; }
OLD_API=1
