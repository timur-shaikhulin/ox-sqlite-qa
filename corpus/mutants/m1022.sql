-- mutant 1022: temp-table pages must lose the writeable flag at end of transaction so a later ROLLBACK can undo them
CREATE TEMP TABLE t(x INTEGER);
INSERT INTO t VALUES(1);
BEGIN;
UPDATE t SET x=2;
ROLLBACK;
SELECT x FROM t;
BEGIN;
INSERT INTO t VALUES(3);
ROLLBACK;
SELECT x FROM t ORDER BY x;
BEGIN;
DELETE FROM t;
ROLLBACK;
SELECT count(*), sum(x) FROM t;
PRAGMA temp.integrity_check;
