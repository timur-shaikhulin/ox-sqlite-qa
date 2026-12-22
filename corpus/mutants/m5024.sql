-- mutant 5024: MATCH with rowid<=N (or rowid=N) must return the row when the first match is exactly N
CREATE VIRTUAL TABLE ft USING fts5(x);
INSERT INTO ft(rowid,x) VALUES(1,'pear');
INSERT INTO ft(rowid,x) VALUES(5,'apple');
INSERT INTO ft(rowid,x) VALUES(9,'apple');
SELECT rowid,x FROM ft WHERE ft MATCH 'apple' AND rowid<=5;
SELECT rowid,x FROM ft WHERE ft MATCH 'apple' AND rowid=5;
SELECT count(*) FROM ft WHERE ft MATCH 'apple' AND rowid BETWEEN 2 AND 5;
SELECT rowid FROM ft WHERE ft MATCH 'apple' AND rowid=9;
