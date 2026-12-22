-- mutant 2014: rowid 16384 needs a 3-byte varint in the table leaf cell
CREATE TABLE t(x TEXT);
INSERT INTO t(rowid,x) VALUES(16383,'a');
INSERT INTO t(rowid,x) VALUES(16384,'b');
INSERT INTO t(rowid,x) VALUES(16385,'c');
SELECT rowid, x FROM t;
SELECT rowid, x FROM t WHERE rowid=16384;
PRAGMA integrity_check;
