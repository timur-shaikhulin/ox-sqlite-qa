# The ORM SeaORM: its synchronous edition, which runs on rusqlite
REPO=SeaQL/sea-orm
COMMIT=84f933dc2e5fd191f0553b19d4f341d295783799
DIR=sea-orm-sync
ARGS=(--test '*' --features tests-features,rusqlite,proxy)
ENVIRONMENT=(DATABASE_URL=sqlite::memory:)
prepare() { # (it takes sea-query from a branch, and has no Cargo.lock)
  sed -i 's/branch = "master"/rev = "a66273028003f2cbf52867fac685a99656276442"/' sea-orm-sync/Cargo.toml
  # (its jiff is 0.2 and rusqlite 0.44's is 1.0)
  sed -i '/^    "with-jiff",$/d' sea-orm-sync/Cargo.toml
}
OLD_API_DEPS=("git/checkouts/sea-query-*/*/sea-query-rusqlite")
OLD_API=1
