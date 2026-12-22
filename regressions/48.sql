SELECT atanh(-0.9), atanh(0.9);
SELECT atanh(-0.99), atanh(0.99);
SELECT atanh(-0.9999), atanh(0.9999);
SELECT atanh(-0.999999999), atanh(0.999999999);
SELECT round(atanh(-0.999999999), 6), round(atanh(0.999999999), 6);
SELECT atanh(-0.9) = -atanh(0.9), atanh(-0.999) = -atanh(0.999);
SELECT round(atanh(-0.999999999999), 4), round(atanh(0.999999999999), 4);
