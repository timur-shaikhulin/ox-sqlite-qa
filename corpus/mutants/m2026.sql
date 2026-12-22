-- mutant 2026: the sorter must order a text before any longer text it prefixes
CREATE TABLE t(x TEXT);
INSERT INTO t VALUES('abcd'),('ab'),('abc'),('a'),('abcde'),('b'),('');
SELECT quote(x) FROM t ORDER BY x;
SELECT quote(x) FROM t ORDER BY x DESC;
CREATE INDEX i ON t(x);
PRAGMA integrity_check;
SELECT quote(x) FROM t WHERE x>='ab' AND x<'abd';
