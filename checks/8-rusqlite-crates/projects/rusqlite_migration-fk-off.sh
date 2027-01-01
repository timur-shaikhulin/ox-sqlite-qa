# The same with foreign keys off when a database is opened, as in a SQLite built
# without -DSQLITE_DEFAULT_FOREIGN_KEYS=1. Three of its tests ask for that, and
# fail with both engines otherwise, as this repository builds SQLite like
# rusqlite's "bundled" feature.
. "$here/projects/rusqlite_migration.sh"
NO_DOCS=1 NO_RENAME=1
prepare() {
  cd rusqlite_migration/src
  sed -i -E 's/^( *)let mut conn = Connection::open_in_memory\(\)\?;$/&\n\1conn.pragma_update(None, "foreign_keys", "OFF")?;/' lib.rs tests/fk_check.rs
  sed -i -E 's/^( *)let mut conn = Connection::open_in_memory\(\)\.unwrap\(\);$/&\n\1conn.pragma_update(None, "foreign_keys", "OFF").unwrap();/' tests/fk_check.rs
  git diff -U0 | grep '^+ '
  [ "$(git diff -U0 | grep -c '^+ ')" = 3 ]
}
