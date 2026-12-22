-- mutant 1013: reading later columns through the cached overflow page list must use the in-page offset
CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT, b TEXT, c TEXT);
INSERT INTO t VALUES(1, printf('%.20000c','a'), (WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i<2000) SELECT group_concat(printf('%06d;',i),'') FROM s), 'tail-of-row');
SELECT substr(a,1,5), substr(b,1,28), substr(b,-28), c FROM t;
SELECT substr(b,7001,28), substr(a,-5), c FROM t;
SELECT c, substr(b,1,14), substr(a,19990,5) FROM t;
PRAGMA integrity_check;
