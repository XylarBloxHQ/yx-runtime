#pragma once
#ifdef __cplusplus
#define FB_BEGIN extern "C" {
#define FB_END }
#else
#define FB_BEGIN
#define FB_END
#endif
#include <stddef.h>

typedef long ssize_t;
typedef long long off_t;
typedef int pid_t;
typedef unsigned uid_t, gid_t;
typedef unsigned short mode_t, nlink_t;
typedef int dev_t;
typedef unsigned long long ino_t;
typedef int blksize_t;
typedef long long blkcnt_t;
typedef unsigned useconds_t;
typedef int suseconds_t;

typedef union {
    char c[128];
    long long l;
} __mbstate_t;

typedef __mbstate_t mbstate_t;
typedef struct _xlocale *locale_t;
typedef long time_t;
typedef unsigned long clock_t;
typedef int wint_t;

struct timespec {
    time_t tv_sec;
    long tv_nsec;
};

struct timeval {
    time_t tv_sec;
    suseconds_t tv_usec;
};
