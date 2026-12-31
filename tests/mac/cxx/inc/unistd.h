#pragma once

#include "_base.h"

FB_BEGIN

#define _POSIX_TIMERS 200112L
#define R_OK 4
#define W_OK 2
#define X_OK 1
#define F_OK 0
#define _SC_NPROCESSORS_ONLN 58
#define _SC_PAGESIZE 29

ssize_t read(int, void *, size_t);
ssize_t write(int, const void *, size_t);
int close(int);
int unlink(const char *);
int rmdir(const char *);
int chdir(const char *);
char *getcwd(char *, size_t);
pid_t getpid(void);
int usleep(useconds_t);
unsigned sleep(unsigned);
long sysconf(int);
int access(const char *, int);
ssize_t readlink(const char *, char *, size_t);
int symlink(const char *, const char *);
int link(const char *, const char *);
int truncate(const char *, off_t);
int ftruncate(int, off_t);
int isatty(int);
int getentropy(void *, size_t);
off_t lseek(int, off_t, int);

FB_END
