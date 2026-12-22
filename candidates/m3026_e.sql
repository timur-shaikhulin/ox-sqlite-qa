-- mutant 3026: the wrong match reaches stored data through INSERT SELECT and DELETE
CREATE TABLE t(id INTEGER PRIMARY KEY, a);
INSERT INTO t VALUES(1,5.0),(2,5),(3,8);
CREATE TABLE log(id, kind, txt);
INSERT INTO log SELECT id, typeof(a), quote(a) FROM t WHERE a=5 AND typeof(a)='real';
DELETE FROM t WHERE id IN (SELECT id FROM t WHERE a=5 AND quote(a)='5.0');
.mode quote
SELECT id, kind, txt FROM log ORDER BY id;
SELECT id, a FROM t ORDER BY id;
