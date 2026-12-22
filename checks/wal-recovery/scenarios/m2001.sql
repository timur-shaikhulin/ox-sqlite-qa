-- mutant 2001: WAL recovery rejects every frame (walDecodeFrame checksum uses pgno instead of the raw word)
PRAGMA journal_mode=WAL;
CREATE TABLE t(x);
INSERT INTO t VALUES(1),(2),(3);
