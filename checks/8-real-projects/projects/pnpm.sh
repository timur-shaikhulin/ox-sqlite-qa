# The package manager's store: the index of all package files is an SQLite database (WAL, several connections and threads)
REPO=pnpm/pnpm
# (the last commit with rusqlite 0.43; the next one goes to 0.44)
COMMIT=5abc639f8861b7f407c36aee070dc71c1a7e4f06
TOOLCHAIN=1.100.1
# Not the server's crates (pnpr-*): they link libsql's own copy of SQLite too, with the same symbols.
ARGS=(-p pnpm-store-dir)
# The crate itself asks for libsqlite3-sys with "bundled"; this makes it link the original's library instead.
ENVIRONMENT=(LIBSQLITE3_SYS_USE_PKG_CONFIG=1)
prepare() { # the direct dependency on libsqlite3-sys has no use beside ox-rusqlite, and the project's lint refuses such ones
  sed -i 's/^unused_dependencies = "deny"/unused_dependencies = "allow"/' Cargo.toml
}
SYS=0.40.0
