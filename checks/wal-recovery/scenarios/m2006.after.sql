-- mutant 2006: rows committed after the first recovery must survive the second one
SELECT x FROM t ORDER BY x;
PRAGMA integrity_check;
