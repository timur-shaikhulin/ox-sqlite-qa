-- mutant 3026: REAL constant against a stored INTEGER, seen as rows and as a runtime error
CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
INSERT INTO t VALUES(1,5),(2,5.0);
.mode quote
SELECT id, b FROM t WHERE b=5.0 AND quote(b)='5' ORDER BY id;
SELECT id, b FROM t WHERE b=5.0 AND typeof(b)='integer' ORDER BY id;
SELECT id FROM t WHERE b=5.0 AND CASE WHEN typeof(b)='integer' THEN abs(-9223372036854775807-id) ELSE 1 END;
SELECT 'done';
