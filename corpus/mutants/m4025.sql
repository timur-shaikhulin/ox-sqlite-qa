-- mutant 4025: timediff wraps into the previous year when stepping back from February
SELECT timediff('2024-02-14','2023-01-15');
SELECT timediff('2024-02-13','2023-01-15');
SELECT timediff('2023-02-14','2022-01-15'), timediff('2024-02-01','2023-01-03');
