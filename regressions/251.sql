ATTACH 'j.db' AS w;
PRAGMA w.journal_mode=truncate;
CREATE TABLE w.t(x);
INSERT INTO w.t VALUES(1);
SELECT count(*) FROM w.t;
DETACH w;
