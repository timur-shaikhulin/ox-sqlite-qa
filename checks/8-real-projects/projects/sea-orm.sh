# The ORM SeaORM: its synchronous edition, which runs on rusqlite
REPO=SeaQL/sea-orm
COMMIT=84f933dc2e5fd191f0553b19d4f341d295783799
DIR=sea-orm-sync
ARGS=(--test '*' --features tests-features,rusqlite,proxy)
ENVIRONMENT=(DATABASE_URL=sqlite::memory:)
prepare() { # (it takes sea-query from a branch, and has no Cargo.lock)
  # (its jiff is 0.2 and rusqlite 0.44 takes 1.0: these values are read and, in prepare_deps, given as text)
  sed -i '/^macro_rules! try_getable_jiff/,/^macro_rules! try_getable_unsigned/ s/\.try_get::<Option<$type>, _>(idx)/.try_get::<Option<String>, _>(idx).map(|o| o.map(|s| s.parse::<$type>().unwrap()))/' sea-orm-sync/src/executor/query.rs
  sed -i 's/branch = "master"/rev = "a66273028003f2cbf52867fac685a99656276442"/' sea-orm-sync/Cargo.toml
}
OLD_API_DEPS=("git/checkouts/sea-query-*/*/sea-query-rusqlite")
OLD_API=1
prepare_deps() { # (see prepare)
  sed -i -E 's/(Value::Jiff(Date|Time|DateTime|Timestamp)\(v\)) => .*/\1 => Ok(ToSqlOutput::Owned(v.as_ref().map(|v| v.to_string()).into())),/' git/checkouts/sea-query-*/*/sea-query-rusqlite/src/lib.rs
}
