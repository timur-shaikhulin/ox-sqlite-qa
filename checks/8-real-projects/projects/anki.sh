# Flash cards; a collection (cards, notes, reviews, media) is a SQLite database, with functions and a collation in Rust, also synced between client and server
REPO=ankitects/anki
COMMIT=fd8bcb46cefe2f8178b28b181c06e73e36d994ec
TOOLCHAIN=1.99.0
APT="protobuf-compiler libssl-dev pkg-config"
# (the translations are submodules)
SUBMODULES=1
# The library, all its tests. The sync tests start their server on 127.0.0.1.
ARGS=(-p anki)
# (the project's build downloads a protoc into out/)
ENVIRONMENT=(PROTOC=/usr/bin/protoc)
OLD_API=1
