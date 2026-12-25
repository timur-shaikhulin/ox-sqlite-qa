-- as hot-journal, with a journal that an earlier commit has left in the folder
PRAGMA cache_size=5;
PRAGMA journal_mode=truncate;
CREATE TABLE t(id INTEGER PRIMARY KEY, b TEXT);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<200) INSERT INTO t SELECT n, printf('%.900c','a') || n FROM c;
INSERT INTO t VALUES(1000,'last commit');
BEGIN;
UPDATE t SET b=printf('%.900c','b') || id;
