ATTACH DATABASE 'aux1.db' AS aux;
PRAGMA journal_mode=WAL;
CREATE TABLE aux.u(x);
INSERT INTO aux.u VALUES(1),(2);
ATTACH 'file:aux1.db?mode=ro' AS ro;
SELECT count(*) FROM ro.u;
