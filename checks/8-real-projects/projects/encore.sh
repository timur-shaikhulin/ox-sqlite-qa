# A backend framework; its local Pub/Sub broker (an NSQ server) keeps messages, deliveries and attempts in SQLite, and its migration library drives SQLite databases
REPO=encoredev/encore
COMMIT=60eb09d2ff79e6b3ffa8f5e5bea8af5480fc3f76
APT="cmake pkg-config clang libclang-dev protobuf-compiler"
# The daemon (encore-cli) also uses SQLite, but builds PostgreSQL's parser, a
# JavaScript bundler and several proxies: too large for one runner.
ARGS=(-p encore-infra-emu -p encore-migrate --features encore-migrate/sqlite)
# The other tests of encore-infra-emu are of its object storage and its Redis,
# which open no database; postgres.rs needs a PostgreSQL server.
FILTER='(package(encore-infra-emu) and (test(/nsq::/) or binary(/^nsq_/))) or (package(encore-migrate) and not binary(postgres))'
