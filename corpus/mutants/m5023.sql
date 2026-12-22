-- mutant 5023: highlight() must close and reopen the marker between adjacent separate phrase hits
CREATE VIRTUAL TABLE ft USING fts5(x);
INSERT INTO ft VALUES('hello world');
INSERT INTO ft VALUES('one hello world two hello');
SELECT highlight(ft,0,'[',']') FROM ft WHERE ft MATCH 'hello OR world' ORDER BY rowid;
SELECT highlight(ft,0,'<b>','</b>') FROM ft WHERE ft MATCH 'hello world' ORDER BY rowid;
SELECT snippet(ft,0,'[',']','...',10) FROM ft WHERE ft MATCH 'hello OR world' ORDER BY rowid;
