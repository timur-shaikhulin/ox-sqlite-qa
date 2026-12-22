-- mutant 2015: 9-byte varint rowids (negative and >= 2^56) must be encoded exactly
CREATE TABLE t(x TEXT);
INSERT INTO t(rowid,x) VALUES(-81985529216486896,'a');
INSERT INTO t(rowid,x) VALUES(-2147483648,'b');
INSERT INTO t(rowid,x) VALUES(72057594574798848,'c');
INSERT INTO t(rowid,x) VALUES(1234567890123456789,'d');
SELECT rowid, x FROM t;
SELECT x FROM t WHERE rowid=-2147483648;
SELECT x FROM t WHERE rowid=72057594574798848;
PRAGMA integrity_check;
