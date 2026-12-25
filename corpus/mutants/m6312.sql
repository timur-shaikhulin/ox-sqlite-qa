-- mutant 6312: a prefix query over several tokens with detail=none must return negative rowids before positive ones
CREATE VIRTUAL TABLE t USING fts5(a, detail=none);
INSERT INTO t(rowid,a) VALUES(-1,'ab'),(1,'aa'),(-9223372036854775807,'ac'),(5,'ab ad'),(-7,'aa ae'),(0,'af'),(9223372036854775807,'ag');
SELECT rowid FROM t WHERE t MATCH 'a*' ORDER BY rowid;
SELECT rowid FROM t WHERE t MATCH 'a*' ORDER BY rowid DESC;
SELECT rowid FROM t WHERE t MATCH 'a*' AND rowid<1 ORDER BY rowid;
SELECT count(*) FROM t WHERE t MATCH 'a*';
INSERT INTO t(t) VALUES('integrity-check');
