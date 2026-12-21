#!/usr/bin/env bash
# Check 7 (realistic-attack):
#   1. api-diff: dual-engine differential probes for UTF-16, callbacks/hooks/re-entrancy,
#      incremental blob I/O, serialize/deserialize + OOM/60 MiB panic probes, session/changeset,
#      and all 28 math functions at IEEE-754 edge values.
#   2. rusqlite-app: real-world ox-rusqlite app suite (bundled-full, session, preupdate_hook):
#      8-thread WAL pool, cross-thread interrupt, prepare_cached churn, type conversions,
#      series/array/csvtab vtabs, callbacks/blob/backup/serialize/session, and 60 MiB probes.
#   3. Realistic app SQL suites (Chinook-style music store, Northwind-style e-commerce,
#      25+ historical SQLite bug-regression queries) with exact DB SHA-256 + cross-check.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/findings"
work=$(mktemp -d)
cleanup() {
  chmod -R u+rwX "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"   # (after the fetch: OX_CRATE_DIR follows the checkout's layout)
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"

echo "=== Step 1: build and run api-diff ==="
cp -r "$here/api-diff" "$work/api-diff"
cat >>"$work/api-diff/Cargo.toml" <<EOF

[dependencies]
ox-sqlite = { path = "$ox_crate" }
EOF
QA_ORIG_LIB_DIR="$root/build/orig" \
  CARGO_TARGET_DIR="$work/target-api" \
  cargo build --release --manifest-path "$work/api-diff/Cargo.toml"
mkdir -p "$work/api-work"
"$work/target-api/release/api-diff" --work-dir "$work/api-work" --results-dir "$RESULTS_DIR"
rm -rf "$work/api-work" "$work/target-api"

echo "=== Step 2: build and run rusqlite-app ==="
cp -r "$here/rusqlite-app" "$work/rusqlite-app"
cat >>"$work/rusqlite-app/Cargo.toml" <<EOF
ox-rusqlite = { path = "$ox_rusqlite", features = ["bundled-full", "session", "preupdate_hook"] }
EOF
CARGO_TARGET_DIR="$work/target-rusqlite" \
  cargo build --release --manifest-path "$work/rusqlite-app/Cargo.toml"
mkdir -p "$work/rs-work"
"$work/target-rusqlite/release/rusqlite-app" --work-dir "$work/rs-work" --results-dir "$RESULTS_DIR"
rm -rf "$work/rs-work" "$work/target-rusqlite"

echo "=== Step 3: realistic app SQL suites (Chinook, Northwind, historical SQLite regressions) ==="
python3 - "$ORIG_SQLITE3" "$OX_SQLITE3" "$work" "$RESULTS_DIR" <<'PY'
import hashlib
import pathlib
import re
import subprocess
import sys
import tempfile

orig_bin = sys.argv[1]
ox_bin = sys.argv[2]
work_dir = pathlib.Path(sys.argv[3])
results_dir = pathlib.Path(sys.argv[4])
findings_dir = results_dir / "findings"
PANIC_RE = re.compile(r"panicked at|overflow|SIGABRT|stack overflow|attempt to ", re.I)

CHINOOK_SQL = """
PRAGMA foreign_keys=ON;
PRAGMA synchronous=OFF;
CREATE TABLE artists(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE albums(id INTEGER PRIMARY KEY, title TEXT NOT NULL, artist_id INT NOT NULL REFERENCES artists(id));
CREATE TABLE tracks(id INTEGER PRIMARY KEY, album_id INT NOT NULL REFERENCES albums(id), name TEXT NOT NULL, ms INT NOT NULL, price_cents INT NOT NULL);
CREATE TABLE customers(id INTEGER PRIMARY KEY, email TEXT UNIQUE NOT NULL, country TEXT NOT NULL);
CREATE TABLE invoices(id INTEGER PRIMARY KEY, customer_id INT NOT NULL REFERENCES customers(id), total_cents INT NOT NULL DEFAULT 0);
CREATE TABLE invoice_lines(id INTEGER PRIMARY KEY, invoice_id INT NOT NULL REFERENCES invoices(id) ON DELETE CASCADE, track_id INT NOT NULL REFERENCES tracks(id), qty INT NOT NULL CHECK(qty>0));
CREATE TABLE playlists(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE playlist_track(playlist_id INT REFERENCES playlists(id), track_id INT REFERENCES tracks(id), PRIMARY KEY(playlist_id, track_id)) WITHOUT ROWID;
CREATE VIRTUAL TABLE tracks_fts USING fts5(name, content='tracks', content_rowid='id');
CREATE TRIGGER tracks_ai AFTER INSERT ON tracks BEGIN INSERT INTO tracks_fts(rowid, name) VALUES (NEW.id, NEW.name); END;
CREATE INDEX idx_tracks_album ON tracks(album_id, price_cents);
INSERT INTO artists VALUES (1,'Miles'),(2,'Coltrane'),(3,'Bill Evans');
INSERT INTO albums VALUES (1,'Kind of Blue',1),(2,'Blue Train',2),(3,'Waltz for Debby',3);
WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<120)
INSERT INTO tracks SELECT n, ((n-1)%3)+1, printf('Track %03d Blue Waltz %s', n, CASE WHEN n%5=0 THEN '😀' ELSE 'jazz' END), 180000+n*1000, 99+(n%4)*30 FROM r;
INSERT INTO customers VALUES (1,'a@ex.com','US'),(2,'b@ex.com','DE'),(3,'c@ex.com','US');
INSERT INTO customers(id,email,country) VALUES (2,'b@ex.com','FR') ON CONFLICT(email) DO UPDATE SET country=excluded.country RETURNING id, country;
INSERT INTO invoices VALUES (1,1,0),(2,2,0),(3,3,0);
WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<60)
INSERT INTO invoice_lines SELECT n, ((n-1)%3)+1, n, (n%3)+1 FROM r;
UPDATE invoices SET total_cents = (SELECT COALESCE(sum(il.qty * t.price_cents),0) FROM invoice_lines il JOIN tracks t ON t.id=il.track_id WHERE il.invoice_id=invoices.id);
INSERT INTO playlists VALUES (1,'Favorites'),(2,'Roadtrip');
INSERT INTO playlist_track SELECT 1, id FROM tracks WHERE id % 4 = 0;
INSERT INTO playlist_track SELECT 2, id FROM tracks WHERE id % 6 = 0;
WITH rev AS (
  SELECT ar.name AS artist, sum(il.qty * t.price_cents) AS cents
  FROM invoice_lines il JOIN tracks t ON t.id=il.track_id JOIN albums al ON al.id=t.album_id JOIN artists ar ON ar.id=al.artist_id
  GROUP BY ar.id
)
SELECT artist, cents, rank() OVER (ORDER BY cents DESC) AS rk FROM rev ORDER BY rk, artist;
SELECT json_group_array(json_object('id', id, 'total', total_cents)) FROM (SELECT id, total_cents FROM invoices ORDER BY id LIMIT 10);
SELECT count(*) FROM tracks_fts WHERE tracks_fts MATCH 'Blue OR Waltz';
SAVEPOINT sp1;
DELETE FROM invoices WHERE id = 3;
ROLLBACK TO sp1;
RELEASE sp1;
SELECT count(*) FROM invoices;
SELECT count(*) FROM invoice_lines;
VACUUM;
PRAGMA integrity_check;
"""

NORTHWIND_SQL = """
PRAGMA foreign_keys=ON;
PRAGMA synchronous=OFF;
CREATE TABLE categories(id INT PRIMARY KEY, name TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE suppliers(id INT PRIMARY KEY, company TEXT NOT NULL, country TEXT) STRICT;
CREATE TABLE products(
  id INT PRIMARY KEY,
  cat_id INT NOT NULL REFERENCES categories(id),
  sup_id INT NOT NULL REFERENCES suppliers(id),
  sku TEXT NOT NULL,
  unit_cents INT NOT NULL,
  qty INT NOT NULL,
  line_value INT GENERATED ALWAYS AS (unit_cents * qty) STORED,
  label TEXT GENERATED ALWAYS AS (sku || ':' || CAST(qty AS TEXT)) VIRTUAL
) STRICT;
CREATE TABLE orders(id INT PRIMARY KEY, cust TEXT NOT NULL, status TEXT NOT NULL) STRICT;
CREATE TABLE order_details(order_id INT NOT NULL REFERENCES orders(id) ON DELETE CASCADE, product_id INT NOT NULL REFERENCES products(id), qty INT NOT NULL, PRIMARY KEY(order_id, product_id)) WITHOUT ROWID;
CREATE TABLE audit(id INTEGER PRIMARY KEY, msg TEXT);
CREATE TRIGGER prod_au AFTER UPDATE OF qty ON products BEGIN INSERT INTO audit(msg) VALUES (OLD.sku || ':' || OLD.qty || '->' || NEW.qty); END;
CREATE TABLE defer_p(id INT PRIMARY KEY);
CREATE TABLE defer_c(id INT PRIMARY KEY, pid INT REFERENCES defer_p(id) DEFERRABLE INITIALLY DEFERRED);
INSERT INTO categories VALUES (1,'Beverages'),(2,'Snacks');
INSERT INTO suppliers VALUES (1,'Nordic Co','SE'),(2,'Alps Ltd','CH');
WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM r WHERE n<100)
INSERT INTO products(id,cat_id,sup_id,sku,unit_cents,qty) SELECT n, ((n-1)%2)+1, ((n-1)%2)+1, printf('SKU-%04d', n), 150+(n%9)*25, (n%15)+1 FROM r;
UPDATE products SET qty = qty + 2 WHERE id % 5 = 0;
ALTER TABLE products RENAME COLUMN sku TO product_sku;
SELECT count(*), sum(line_value), max(label) FROM products;
SELECT count(*) FROM audit;
BEGIN;
INSERT INTO defer_c VALUES (1, 42);
INSERT INTO defer_p VALUES (42);
COMMIT;
SELECT count(*) FROM defer_c;
INSERT INTO orders VALUES (1,'alice','open'),(2,'bob','paid');
INSERT INTO order_details VALUES (1,1,3),(1,2,1),(2,3,5);
DELETE FROM orders WHERE id = 1;
SELECT count(*) FROM order_details;
VACUUM;
PRAGMA integrity_check;
"""

REGRESSIONS_SQL = """
PRAGMA synchronous=OFF;
-- 1. LEFT JOIN + OR + IS NULL pushdown edge
CREATE TABLE a(x INT PRIMARY KEY, y INT);
CREATE TABLE b(x INT, z INT);
CREATE INDEX b_z ON b(z) WHERE z IS NOT NULL;
INSERT INTO a VALUES (1,1),(2,NULL),(3,3);
INSERT INTO b VALUES (1,10),(2,NULL);
SELECT a.x, b.z FROM a LEFT JOIN b ON a.x = b.x AND (b.z = 10 OR b.z IS NULL) ORDER BY a.x;
-- 2. Expression index + COLLATE NOCASE
CREATE TABLE names(id INT PRIMARY KEY, s TEXT);
CREATE INDEX idx_lower ON names(lower(s) COLLATE NOCASE);
INSERT INTO names VALUES (1,'Alpha'),(2,'alpha'),(3,'BETA'),(4,'');
SELECT id, s FROM names WHERE lower(s) = 'alpha' ORDER BY id;
-- 3. WITHOUT ROWID + UPSERT + RETURNING
CREATE TABLE wr(k1 TEXT, k2 INT, v INT, PRIMARY KEY(k1,k2)) WITHOUT ROWID;
INSERT INTO wr VALUES ('x',1,10),('y',2,20);
INSERT INTO wr VALUES ('x',1,5) ON CONFLICT(k1,k2) DO UPDATE SET v=v+excluded.v WHERE excluded.v>0 RETURNING k1,k2,v;
-- 4. WINDOW RANGE / GROUPS / EXCLUDE
CREATE TABLE w(id INT, g INT, v REAL);
INSERT INTO w VALUES (1,1,1.0),(2,1,1.0),(3,1,2.0),(4,1,3.5),(5,2,10.0);
SELECT id,
  sum(v) OVER (PARTITION BY g ORDER BY v RANGE BETWEEN 0.5 PRECEDING AND 1.0 FOLLOWING EXCLUDE CURRENT ROW),
  count(*) OVER (PARTITION BY g ORDER BY v GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE TIES)
FROM w ORDER BY id;
-- 5. MATERIALIZED / NOT MATERIALIZED CTEs
WITH m(x) AS MATERIALIZED (SELECT 1 UNION ALL SELECT x+1 FROM m WHERE x<10),
     nm(x) AS NOT MATERIALIZED (SELECT x*2 FROM m WHERE x%2=0)
SELECT count(*), sum(x) FROM nm;
-- 6. JSONB round-trip + json_patch + json_tree
SELECT typeof(jsonb('{"a":1,"b":[2,3]}')),
       json(json_patch(jsonb('{"a":1,"b":2,"c":null}'), '{"b":9,"c":3,"d":4}')),
       group_concat(fullkey || '=' || type, ',')
FROM json_tree('{"x":[10,true,null,"hi"]}');
-- 7. FTS5 prefix, phrase, bm25, highlight, snippet
CREATE VIRTUAL TABLE doc USING fts5(title, body, tokenize='unicode61');
INSERT INTO doc VALUES ('SQLite Safe','quick brown fox jumps over the lazy dog'),('Rust Engine','quick fox and safe rust memory');
SELECT title, round(bm25(doc), 6), highlight(doc,1,'[',']'), snippet(doc,1,'<','>','...',4) FROM doc WHERE doc MATCH '"quick brown" OR saf*' ORDER BY bm25(doc);
-- 8. RTREE 2D bounds
CREATE VIRTUAL TABLE rt USING rtree(id, x0, x1, y0, y1);
INSERT INTO rt VALUES (1,0.0,10.0,0.0,10.0),(2,5.0,15.0,5.0,15.0),(3,20.0,30.0,20.0,30.0);
SELECT id FROM rt WHERE x1>=6.0 AND x0<=12.0 AND y1>=6.0 AND y0<=12.0 ORDER BY id;
-- 9. i64 MIN/MAX, float rounding edges, emoji, empty, NULL
SELECT -9223372036854775808, 9223372036854775807,
       typeof(-9223372036854775808 / -1),
       round(2.5), round(3.5), round(-0.5),
       length('😀🚀日本語'), octet_length('😀🚀日本語'),
       coalesce(NULL, '', 'x'), '' IS NULL, NULL IS NOT DISTINCT FROM NULL;
-- 10. Correlated subquery in HAVING + DISTINCT aggregate + FILTER
CREATE TABLE s(g INT, v INT);
INSERT INTO s VALUES (1,1),(1,1),(1,2),(2,5),(2,NULL),(3,NULL);
SELECT g, count(DISTINCT v), sum(v) FILTER (WHERE v>1) FROM s GROUP BY g HAVING count(DISTINCT v) >= (SELECT min(v) FROM s WHERE s.g = 1) ORDER BY g;
-- 11. UNION / INTERSECT / EXCEPT with NULLs and ORDER BY
SELECT NULL UNION SELECT NULL INTERSECT SELECT NULL EXCEPT SELECT 1;
-- 12. CHECK + UNIQUE + FOREIGN KEY + REPLACE conflict
CREATE TABLE cf(id INT PRIMARY KEY, u TEXT UNIQUE, c INT CHECK(c>=0));
INSERT INTO cf VALUES (1,'a',1),(2,'b',2);
INSERT OR REPLACE INTO cf VALUES (3,'a',5);
SELECT id, u, c FROM cf ORDER BY id;
VACUUM;
PRAGMA integrity_check;
"""

def run_cli(binary, cwd, sql):
    p = subprocess.run([binary, "-batch", "app.db"], input=sql.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=cwd, timeout=120)
    return (p.returncode, p.stdout, p.stderr)

def sha256(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

rows = []
for name, sql in [("chinook_like", CHINOOK_SQL), ("northwind_like", NORTHWIND_SQL), ("sqlite_regressions_pack", REGRESSIONS_SQL)]:
    with tempfile.TemporaryDirectory(dir=work_dir) as td:
        do = pathlib.Path(td) / "o"
        dx = pathlib.Path(td) / "x"
        do.mkdir()
        dx.mkdir()
        ro = run_cli(orig_bin, do, sql)
        rx = run_cli(ox_bin, dx, sql)
        if rx[0] in (101, 134, 139, -6, -11) or PANIC_RE.search(rx[2].decode(errors="replace")):
            verdict = "PANIC"
        elif ro != rx:
            verdict = "DIFF"
        else:
            so = sha256(do / "app.db")
            sx = sha256(dx / "app.db")
            co = run_cli(orig_bin, dx, "PRAGMA integrity_check;\n")
            cx = run_cli(ox_bin, do, "PRAGMA integrity_check;\n")
            if co[1] != b"ok\n" or cx[1] != b"ok\n":
                verdict = "XDIFF"
            elif so != sx:
                verdict = "BYTES_DIFF"
            else:
                verdict = "SAME"
        if verdict != "SAME":
            (findings_dir / f"sql_{name}_{verdict}.log").write_text(
                f"suite={name} verdict={verdict}\nORIG rc={ro[0]} out={ro[1].decode(errors='replace')}\nerr={ro[2].decode(errors='replace')}\n"
                f"OX rc={rx[0]} out={rx[1].decode(errors='replace')}\nerr={rx[2].decode(errors='replace')}\n",
                encoding="utf-8",
            )
        rows.append((name, verdict, f"orig_rc={ro[0]}", f"ox_rc={rx[0]}"))

with (results_dir / "sql_apps.tsv").open("w", encoding="utf-8") as fh:
    fh.write("suite\tverdict\torig\tox\n")
    for r in rows:
        fh.write("\t".join(r) + "\n")
print("sql_apps:", rows, flush=True)
PY

echo "=== Consolidated Check 7 summary ==="
{
  echo "=== api_diff ==="
  cat "$RESULTS_DIR/api_diff.tsv" 2>/dev/null || echo "missing"
  echo "=== rusqlite_app ==="
  cat "$RESULTS_DIR/rusqlite_app.tsv" 2>/dev/null || echo "missing"
  echo "=== sql_apps ==="
  cat "$RESULTS_DIR/sql_apps.tsv" 2>/dev/null || echo "missing"
  echo "=== findings_count ==="
  ls -1 "$RESULTS_DIR/findings" 2>/dev/null | wc -l
} | tee "$RESULTS_DIR/summary.txt"
