-- mutant 3023: the affinity stored in P5 of the comparison opcode must stay BLOB (seen directly in EXPLAIN bytecode)
CREATE TABLE t(a TEXT, b TEXT, c);
EXPLAIN SELECT a=b, a<b, a IS b, c=b, c>=b FROM t;
EXPLAIN SELECT 1 FROM t WHERE a=b;
EXPLAIN SELECT 1 FROM t WHERE c<>b;
EXPLAIN SELECT CASE WHEN a>b THEN 1 ELSE 0 END FROM t;
EXPLAIN SELECT CAST('1.0' AS TEXT)=CAST('1' AS TEXT);
