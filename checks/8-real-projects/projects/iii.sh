# iii: backend engine; its trace archive (spans and tags, WAL, retention) is a SQLite file
REPO=iii-hq/iii
COMMIT=e2d9ad6322a1b82e5e2d502ac07c92c95ddb143d
TOOLCHAIN=1.100.0
ARGS=(-p iii --all-features --lib --test trace_storage_e2e --test observability_sampling_archive --test observability_configuration_e2e)
# only the tests of the archive: the engine's other tests open no database, and its CI says
# that several of them share state in one process, which a process for each test does not give
FILTER='binary(trace_storage_e2e) or binary(observability_sampling_archive) or test(/^workers::observability::trace_store::/) or test(/^workers::observability::(tests|otel::tests)::.*archive/) or (binary(observability_configuration_e2e) and test(/^trace_storage_/))'
ENVIRONMENT=(SKIP_UI_BUILD=1)      # the built pages are in the repository: no pnpm
