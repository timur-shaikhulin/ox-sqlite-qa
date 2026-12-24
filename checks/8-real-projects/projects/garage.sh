# An S3-compatible distributed object store; with db_engine = "sqlite" all its metadata is in SQLite (r2d2 pool, WAL)
REPO=deuxfleurs-org/garage
COMMIT=d6ae3c216bbf584c617bd2afc8e48a3abf173b71
TOOLCHAIN=1.95.0
APT="protobuf-compiler cmake pkg-config"
# The database layer's own test, and the integration tests, which start a
# real server and speak S3, K2V and the admin API with it.
ARGS=(-p garage_db -p garage)
# (as the project's own CI job tests-sqlite; the default would be LMDB)
ENVIRONMENT=(GARAGE_TEST_INTEGRATION_DB_ENGINE=sqlite)
# Every process of a test starts its server on the same ports, in the same folder.
THREADS=1
