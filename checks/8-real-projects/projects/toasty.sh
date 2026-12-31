# The ORM of the Tokio project; its driver integration suite over SQLite
REPO=tokio-rs/toasty
COMMIT=0e1ac9d9b436467f3ba1b4c6dad7f8044039a235
TOOLCHAIN=1.98.1
# (only the test programs that open SQLite; not tests/ui*.rs, which start cargo
# outside the folder where the stand-in is set, nor those of the other databases)
ARGS=(-p tests -p toasty --test sqlite --test sqlite_pragma --test capability_dispatch
  --test connect_bad_url --test connect_memory_url --test json_borrowed_setters
  --test schema_comments --test tracing
  --test pool_sweep --test migration_crlf --test worker_gone_no_panic)
# The project's CI builds with one job: the suite's code takes much memory.
ENVIRONMENT=(CARGO_BUILD_JOBS=2)
SYS=0.40.0
OLD_API=1
