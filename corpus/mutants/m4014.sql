-- mutant 4014: integer text goes through the floating point path under numeric affinity and loses exactness
CREATE TABLE t(x INTEGER);
INSERT INTO t VALUES('9223372036854775807'),('1234567890123456789'),('-9223372036854775807'),('9007199254740993');
SELECT typeof(x), x FROM t ORDER BY rowid;
