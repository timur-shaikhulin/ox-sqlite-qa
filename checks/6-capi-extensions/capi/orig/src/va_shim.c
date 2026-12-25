#include <stdarg.h>

typedef struct sqlite3_str sqlite3_str;

extern char *sqlite3_vmprintf(const char *zFormat, va_list ap);
extern char *sqlite3_vsnprintf(int n, char *zBuf, const char *zFormat, va_list ap);
extern void sqlite3_str_vappendf(sqlite3_str *p, const char *zFormat, va_list ap);

char *qa_vmprintf(const char *zFormat, ...) {
    va_list ap;
    va_start(ap, zFormat);
    char *r = sqlite3_vmprintf(zFormat, ap);
    va_end(ap);
    return r;
}

char *qa_vsnprintf(int n, char *zBuf, const char *zFormat, ...) {
    va_list ap;
    va_start(ap, zFormat);
    char *r = sqlite3_vsnprintf(n, zBuf, zFormat, ap);
    va_end(ap);
    return r;
}

void qa_str_vappendf(sqlite3_str *p, const char *zFormat, ...) {
    va_list ap;
    va_start(ap, zFormat);
    sqlite3_str_vappendf(p, zFormat, ap);
    va_end(ap);
}
