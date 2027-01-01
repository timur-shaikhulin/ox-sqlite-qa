/* The calls of the system that read, write, sync and truncate files, in the place of the C
 * library's own: the program's symbols come first, for SQLite in C and for Rust's standard
 * library (so for ox-sqlite) alike. While armed, the calls of one kind on files below one folder
 * are counted, and the Nth fails. All else goes to the kernel unchanged.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/uio.h>
#include <unistd.h>

enum { READ = 1, WRITE, FULL, SYNC, TRUNC, LIE };   /* (the same numbers as in engines.rs) */

static int kind;             /* 0: not armed */
static long at, count, fired;
static int stay, trace;
static int torn_fd = -1;     /* FULL: half was written, the rest fails */
static char dir[512], first[256];

void nth_arm(int k, long n, int keep, const char *d) {
  kind = k; at = n; stay = keep; count = fired = 0; torn_fd = -1; first[0] = 0;
  snprintf(dir, sizeof dir, "%s", d);
}
void nth_disarm(void) { kind = 0; }
void nth_trace(int on) { trace = on; }
long nth_count(void) { return count; }
long nth_fired(void) { return fired; }
const char *nth_first(void) { return first; }

/* Is this call the one that fails? */
static int hit(int a, int b, int fd, const char *op, size_t n, long off) {
  char link[64], to[512];
  const char *name;
  ssize_t k;
  int mine, hits;
  if (!kind) return 0;
  mine = kind == a || kind == b;
  if (!mine && !trace) return 0;
  snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
  k = syscall(SYS_readlink, link, to, sizeof to - 1);
  if (k < 0) return 0;
  to[k] = 0;
  /* a file in the folder, or the folder itself (it is synced too) */
  if (!strncmp(to, dir, strlen(dir))) name = to + strlen(dir);
  else if (!strncmp(to, dir, k) && !strcmp(dir + k, "/")) name = "(folder)";
  else return 0;
  hits = 0;
  if (mine) {
    count++;
    hits = count == at || (stay && count > at) || fd == torn_fd;
    if (hits && !fired++) snprintf(first, sizeof first, "%s %s %zu@%ld", op, name, n, off);
  }
  if (trace) {
    char line[700];
    int m = snprintf(line, sizeof line, "  io %s%s %s %zu@%ld\n", hits ? "FAILS " : "", op, name, n, off);
    syscall(SYS_write, 2, line, m);
  }
  return hits;
}

static ssize_t bad(int e) { errno = e; return -1; }

/* A write that fails: nothing (EIO), or half of it and then no space, or a lie. The number of
 * bytes that the caller writes in this call; -1: errno is set; -2: say that all is written. */
static ssize_t part(int fd, size_t n) {
  if (kind == LIE) return -2;
  if (kind == WRITE) return bad(EIO);
  if (torn_fd < 0 && count == at && n > 1) { torn_fd = fd; return n / 2; }
  torn_fd = -1;
  return bad(ENOSPC);
}
#define WRITES(op, off) \
  if (hit(WRITE, FULL, fd, op, n, off) || (kind == LIE && hit(LIE, LIE, fd, op, n, off))) { \
    ssize_t p = part(fd, n); \
    if (p == -2) return n; \
    if (p < 0) return p; \
    n = p; \
  }

ssize_t read(int fd, void *b, size_t n) {
  if (hit(READ, READ, fd, "read", n, -1)) return bad(EIO);
  return syscall(SYS_read, fd, b, n);
}
ssize_t readv(int fd, const struct iovec *v, int c) {
  if (hit(READ, READ, fd, "readv", c, -1)) return bad(EIO);
  return syscall(SYS_readv, fd, v, c);
}
ssize_t pread64(int fd, void *b, size_t n, off64_t off) {
  if (hit(READ, READ, fd, "pread", n, off)) return bad(EIO);
  return syscall(SYS_pread64, fd, b, n, off);
}
ssize_t pread(int fd, void *b, size_t n, off_t off) { return pread64(fd, b, n, off); }

ssize_t write(int fd, const void *b, size_t n) {
  /* (a lie has to move the file's position, as a write does) */
  size_t all = n;
  if (kind == LIE) { if (hit(LIE, LIE, fd, "write", n, -1)) { lseek(fd, all, SEEK_CUR); return all; } }
  else { WRITES("write", -1L) }
  return syscall(SYS_write, fd, b, n);
}
ssize_t pwrite64(int fd, const void *b, size_t n, off64_t off) {
  WRITES("pwrite", (long)off)
  return syscall(SYS_pwrite64, fd, b, n, off);
}
ssize_t pwrite(int fd, const void *b, size_t n, off_t off) { return pwrite64(fd, b, n, off); }
ssize_t writev(int fd, const struct iovec *v, int c) {
  if (hit(WRITE, FULL, fd, "writev", c, -1)) return bad(kind == WRITE ? EIO : ENOSPC);
  return syscall(SYS_writev, fd, v, c);
}

int fsync(int fd) {
  if (hit(SYNC, SYNC, fd, "fsync", 0, 0)) return bad(EIO);
  return syscall(SYS_fsync, fd);
}
int fdatasync(int fd) {
  if (hit(SYNC, SYNC, fd, "fdatasync", 0, 0)) return bad(EIO);
  return syscall(SYS_fdatasync, fd);
}
int ftruncate64(int fd, off64_t n) {
  if (hit(TRUNC, TRUNC, fd, "ftruncate", 0, n)) return bad(EIO);
  return syscall(SYS_ftruncate, fd, n);
}
int ftruncate(int fd, off_t n) { return ftruncate64(fd, n); }
