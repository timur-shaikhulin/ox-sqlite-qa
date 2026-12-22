-- mutant 2009: the transaction committed after ROLLBACK TO must survive recovery
SELECT count(*), max(id) FROM t;
SELECT substr(b,1,1) AS c, count(*) FROM t GROUP BY c ORDER BY c;
PRAGMA integrity_check;
