-- nothing of the transaction may be seen
SELECT count(*), sum(b LIKE 'a%'), max(id) FROM t;
SELECT count(*) FROM t WHERE b > 'b';
PRAGMA integrity_check;
