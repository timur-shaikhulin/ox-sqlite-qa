-- mutant 1011: auto_vacuum pointer-map type of right children after splitting interior pages
PRAGMA page_size=512;
PRAGMA auto_vacuum=1;
CREATE TABLE t(k TEXT PRIMARY KEY, v INTEGER) WITHOUT ROWID;
WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<300) INSERT INTO t SELECT printf('%05d%.80c', i*2, 'p'), i FROM c;
PRAGMA integrity_check;
WITH RECURSIVE c(i) AS (SELECT 300 UNION ALL SELECT i-1 FROM c WHERE i>1) INSERT INTO t SELECT printf('%05d%.80c', i*2-1, 'q'), i FROM c;
PRAGMA integrity_check;
DELETE FROM t WHERE v BETWEEN 50 AND 200;
PRAGMA integrity_check;
SELECT count(*), sum(v), min(substr(k,1,5)), max(substr(k,1,5)) FROM t;
PRAGMA page_count;
