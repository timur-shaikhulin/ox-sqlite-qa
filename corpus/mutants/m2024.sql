-- mutant 2024: COLLATE RTRIM with a left operand that shrinks to one character
SELECT 'a ' = 'a' COLLATE RTRIM;
SELECT 'a' = 'a ' COLLATE RTRIM;
SELECT 'a    ' = 'a' COLLATE RTRIM;
SELECT 'b ' < 'a' COLLATE RTRIM;
CREATE TABLE t(x TEXT COLLATE RTRIM);
INSERT INTO t VALUES('b '),('a'),('a  '),('c '),('');
SELECT quote(x) FROM t ORDER BY x, rowid;
SELECT count(*) FROM t WHERE x='c';
CREATE INDEX i ON t(x);
SELECT quote(x) FROM t WHERE x='a' ORDER BY rowid;
PRAGMA integrity_check;
