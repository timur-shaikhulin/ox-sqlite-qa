# The SQLite stores of the Matrix client SDK: room state, events, media and encryption keys
REPO=matrix-org/matrix-rust-sdk
COMMIT=cfcc7542404abd13df2f0eb578aa659cae521871
# (the features of the project's own CI, and bundled)
ARGS=(-p matrix-sdk-sqlite --features crypto-store,testing,bundled)
OLD_API=1
