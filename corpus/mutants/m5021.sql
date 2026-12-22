-- mutant 5021: DROP COLUMN on a table with a STORED generated column must keep the stored value
CREATE TABLE t(a INTEGER, b TEXT, c AS (a*10) STORED, d TEXT);
INSERT INTO t(a,b,d) VALUES(1,'x','dee1');
INSERT INTO t(a,b,d) VALUES(2,'y','dee2');
ALTER TABLE t DROP COLUMN b;
SELECT quote(a),quote(c),quote(d) FROM t ORDER BY a;
CREATE TABLE w(k PRIMARY KEY, b, c AS (k||'!') STORED, d) WITHOUT ROWID;
INSERT INTO w(k,b,d) VALUES('k1','x','dee');
ALTER TABLE w DROP COLUMN b;
SELECT quote(k),quote(c),quote(d) FROM w ORDER BY k;
PRAGMA integrity_check;
