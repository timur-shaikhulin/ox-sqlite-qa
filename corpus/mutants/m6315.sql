-- mutant 6315: a merge must keep the delete marker of a row that an older level still holds
CREATE VIRTUAL TABLE t USING fts5(a);
INSERT INTO t(t,rank) VALUES('pgsz',64);
INSERT INTO t(t,rank) VALUES('usermerge',2);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<300) INSERT INTO t(rowid,a) SELECT i,'w'||i||' common' FROM n;
WITH RECURSIVE n(i) AS (SELECT 301 UNION ALL SELECT i+1 FROM n WHERE i<600) INSERT INTO t(rowid,a) SELECT i,'w'||i||' common' FROM n;
INSERT INTO t(t) VALUES('optimize');
DELETE FROM t WHERE rowid=5;
INSERT INTO t(rowid,a) VALUES(1001,'p');
INSERT INTO t(t,rank) VALUES('merge',100);
SELECT rowid FROM t WHERE t MATCH 'w5';
SELECT count(*) FROM t WHERE t MATCH 'common';
INSERT INTO t(t) VALUES('integrity-check');
