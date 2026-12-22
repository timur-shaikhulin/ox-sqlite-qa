-- mutant 3019: the jump-if-NULL flag handed down to columns, comparisons, IN and BETWEEN, seen in rows and in EXPLAIN bytecode
CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER);
INSERT INTO t VALUES(1,1),(2,0),(3,NULL),(4,3);
SELECT 'gt-true', id FROM t WHERE (x>0) IS TRUE ORDER BY id;
SELECT 'gt-false', id FROM t WHERE (x>0) IS FALSE ORDER BY id;
SELECT 'in-true', id FROM t WHERE (x IN (1,3,5)) IS TRUE ORDER BY id;
SELECT 'in-false', id FROM t WHERE (x IN (1,3,5)) IS FALSE ORDER BY id;
SELECT 'between-true', id FROM (SELECT id, x FROM t) WHERE (x BETWEEN 1 AND 2) IS TRUE ORDER BY id;
SELECT 'between-false', id FROM (SELECT id, x FROM t) WHERE (x BETWEEN 1 AND 2) IS FALSE ORDER BY id;
EXPLAIN SELECT id FROM t WHERE x IS TRUE;
EXPLAIN SELECT id FROM t WHERE x IS FALSE;
EXPLAIN SELECT id FROM t WHERE (x>0) IS TRUE;
EXPLAIN SELECT id FROM t WHERE (x>0) IS FALSE;
