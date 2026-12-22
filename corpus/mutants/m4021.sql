-- mutant 4021: the invalid time 24:01 is accepted
SELECT quote(time('24:01')), quote(datetime('2024-01-01 24:01')), quote(julianday('2024-01-01T24:01:00'));
SELECT quote(time('24:00')), quote(time('24:00:01')), quote(time('24:02'));
