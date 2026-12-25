ATTACH 'file:v_unix_excl.db?vfs=unix-excl' AS a;
PRAGMA a.journal_mode=WAL;
ATTACH 'file:v_unix_excl.db?vfs=unix-excl&mode=ro' AS r;
