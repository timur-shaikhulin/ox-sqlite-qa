-- mutant 4018: julian day of every March date is computed wrong
SELECT julianday('2024-03-15'), julianday('2023-03-01'), julianday('1900-03-31');
SELECT unixepoch('2024-03-01 12:00:00'), date('2024-03-15','+1 day'), date('2023-03-01','-1 day');
SELECT strftime('%j %w %U','2024-03-15');
