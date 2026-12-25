SELECT count(*), sum(b LIKE 'a%'), max(id) FROM t;
SELECT b FROM t WHERE id=1000;
PRAGMA integrity_check;
