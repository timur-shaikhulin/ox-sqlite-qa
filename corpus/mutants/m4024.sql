-- mutant 4024: strftime %p/%P says AM during the 12 o'clock hour
SELECT strftime('%p %P %I %l','12:30'), strftime('%p %P','2024-01-01 12:00:00');
SELECT strftime('%p %P','11:59:59'), strftime('%p %P','13:00');
