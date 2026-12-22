-- mutant 4008: an empty formatted result becomes NULL instead of ''
SELECT typeof(printf('%s','')), quote(printf('')), quote(format('%.0s','abc')), coalesce(printf('%s',''),'was-null');
SELECT typeof(strftime('','2024-01-01')), quote(strftime('','2024-01-01'));
SELECT typeof(group_concat(column1)), quote(group_concat(column1)) FROM (VALUES(''));
CREATE TABLE t(a,b,c);
INSERT INTO t VALUES(printf('%s',''), printf(''), strftime('','2024-01-01'));
SELECT typeof(a), typeof(b), typeof(c) FROM t;
