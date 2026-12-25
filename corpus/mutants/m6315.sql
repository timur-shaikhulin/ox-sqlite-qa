-- mutant 6315: a merge must keep the delete markers of rows that an older level still holds
CREATE VIRTUAL TABLE t USING fts5(a);
INSERT INTO t(t,rank) VALUES('pgsz',64);
INSERT INTO t(t,rank) VALUES('usermerge',2);
-- two rounds of two segments each: level 0 to level 1, then both of level 1 to level 2
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100) INSERT INTO t(rowid,a) SELECT i,'w'||i||' common' FROM n;
WITH RECURSIVE n(i) AS (SELECT 101 UNION ALL SELECT i+1 FROM n WHERE i<200) INSERT INTO t(rowid,a) SELECT i,'w'||i||' common' FROM n;
INSERT INTO t(t,rank) VALUES('merge',10000);
WITH RECURSIVE n(i) AS (SELECT 201 UNION ALL SELECT i+1 FROM n WHERE i<300) INSERT INTO t(rowid,a) SELECT i,'w'||i||' common' FROM n;
WITH RECURSIVE n(i) AS (SELECT 301 UNION ALL SELECT i+1 FROM n WHERE i<400) INSERT INTO t(rowid,a) SELECT i,'w'||i||' common' FROM n;
INSERT INTO t(t,rank) VALUES('merge',10000);
-- two small segments on level 0, merged to level 1 while level 2 stays
DELETE FROM t WHERE rowid IN (5,250);
INSERT INTO t(rowid,a) VALUES(1001,'p');
INSERT INTO t(t,rank) VALUES('merge',10000);
SELECT rowid FROM t WHERE t MATCH 'w5';
SELECT rowid FROM t WHERE t MATCH 'w250';
SELECT count(*) FROM t WHERE t MATCH 'common';
INSERT INTO t(t) VALUES('integrity-check');
