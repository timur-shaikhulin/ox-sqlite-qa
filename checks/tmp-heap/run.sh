#!/usr/bin/env bash
set -u
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
out="$RESULTS_DIR/probe.txt"
: > "$out"

run_one() {
  local label="$1" engine="$2" limit="$3" sql="$4"
  local d rc err
  d=$(mktemp -d)
  if [ "$limit" = "0" ]; then
    printf '%s\n' "$sql" > "$d/case.sql"
  else
    printf 'PRAGMA hard_heap_limit=%s;\n%s\n' "$limit" "$sql" > "$d/case.sql"
  fi
  (cd "$d" && timeout 60 "$engine" -batch test.db < case.sql > out.txt 2> err.txt)
  rc=$?
  err=$(tr '\n' ' ' < "$d/err.txt" | sed 's/ *$//')
  printf '%s limit=%s rc=%d err=%s\n' "$label" "$limit" "$rc" "$err" | tee -a "$out"
  rm -rf "$d"
}

c001_line7=$(cat << 'EOF'
ATTACH ':memory:' AS m;
PRAGMA m.page_size=4096;
CREATE TABLE m.t(x);
WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<25) INSERT INTO m.t SELECT zeroblob(100000000) FROM c;
SELECT count(*) FROM m.t;
WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<25) INSERT INTO m.t SELECT zeroblob(100000000) FROM c;
EOF
)

c002=$(cat << 'EOF'
.mode quote
PRAGMA trusted_schema=0;
ATTACH ':memory:' AS m;
PRAGMA m.page_size=16384;
CREATE TABLE m.t(id INTEGER PRIMARY KEY, x BLOB);
CREATE INDEX m.mut_i169 ON t(lower(x), id COLLATE NOCASE);
CREATE INDEX m.mut_i362 ON t(id, typeof(x) COLLATE RTRIM DESC);
INSERT INTO m.t VALUES(1, zeroblob(100000000));
INSERT INTO m.t VALUES(2, zeroblob(100000000));
INSERT INTO m.t VALUES(3, zeroblob(100000000));
INSERT INTO m.t VALUES(4, zeroblob(100000000));
INSERT INTO m.t VALUES(5, zeroblob(100000000));
INSERT INTO m.t VALUES(6, zeroblob(100000000));
INSERT INTO m.t VALUES(7, zeroblob(100000000));
INSERT INTO m.t VALUES(8, zeroblob(100000000));
INSERT INTO m.t VALUES(9, zeroblob(100000000));
ANALYZE;
EOF
)

c003=$(cat << 'EOF'
ATTACH ':memory:' AS m;
CREATE TABLE m.t(x);
WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<24 LIMIT 100000) INSERT INTO m.t SELECT zeroblob(100000000) FROM c;
SELECT octet_length(zeroblob(900000000)||x'00');
EOF
)

c004=$(cat << 'EOF'
.mode quote
ATTACH ':memory:' AS m;
CREATE TABLE m.t(x);
CREATE INDEX m.mut_i669 ON t(lower(x));
WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<25) INSERT INTO m.t SELECT zeroblob(100000000) FROM c;
EOF
)

for name in c001_line7 c002 c003 c004; do
  eval "sql=\$$name"
  run_one "${name}(ox)" "$OX_SQLITE3" 0 "$sql"
  for lim in 4000000000 4294967296 4500000000 5000000000 5500000000 6500000000 0; do
    run_one "${name}(orig)" "$ORIG_SQLITE3" "$lim" "$sql"
  done
done
exit 0
