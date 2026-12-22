-- mutant 4016: 16-digit hex literals are rejected as too big
SELECT 0xffffffffffffffff;
SELECT 0x8000000000000000;
SELECT 0x7fffffffffffffff, 0x000001234567890abcdef;
