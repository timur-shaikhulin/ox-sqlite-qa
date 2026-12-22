-- mutant 2017: negative 2-byte integers decoded by sqlite3VdbeSerialGet (sorter tail compare, index rowid, index keys)
CREATE TABLE t(a TEXT, b INTEGER, c TEXT);
INSERT INTO t(rowid,a,b,c) VALUES(-1000,'x',-2000,'r1'),(-500,'x',7,'r2'),(-200,'y',-300,'r3'),(5,'x',-400,'r4'),(6,'x',300,'r5');
SELECT a, b, c FROM t ORDER BY a, b;
SELECT b FROM t ORDER BY b;
CREATE INDEX i ON t(a,b);
SELECT rowid, b, c FROM t INDEXED BY i WHERE a='x';
SELECT c FROM t INDEXED BY i WHERE a='y' AND b=-300;
DELETE FROM t WHERE a='y';
SELECT c FROM t ORDER BY c;
PRAGMA integrity_check;
