-- mutant 2001: committed rows must survive recovery of the leftover WAL
SELECT x FROM t ORDER BY x;
PRAGMA integrity_check;
