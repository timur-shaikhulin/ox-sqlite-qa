-- mutant 4005: text of an IntReal register is one byte short ('5.' instead of '5.0'), seen through RETURNING x||'' on a REAL column
CREATE TABLE t(x REAL, n INTEGER);
INSERT INTO t(x,n) VALUES(5,1),(-12,2),(0,3),('40',4) RETURNING n, x||'', length(x||''), hex(x||''), x;
UPDATE t SET x=7 WHERE n=1 RETURNING x||'', length(x||''), x;
INSERT INTO t(x,n) VALUES(100000,5) RETURNING printf('[%s]',x), x||'', x;
CREATE TABLE log(s TEXT);
INSERT INTO log SELECT x||'' FROM t ORDER BY rowid;
SELECT s, length(s) FROM log ORDER BY rowid;
CREATE TABLE g(x REAL CHECK(length(x||'')>=3), y TEXT AS (x||'') STORED);
INSERT INTO g(x) VALUES(5) RETURNING x||'', y||'|';
SELECT x, y, hex(y) FROM g;
