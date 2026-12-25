-- killed between transactions: no journal to roll back, only what keeps other programs out may be left
CREATE TABLE t(x);
INSERT INTO t VALUES(1),(2),(3);
BEGIN;
INSERT INTO t VALUES(4);
COMMIT;
