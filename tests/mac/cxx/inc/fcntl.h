#pragma once

#include "_base.h"

FB_BEGIN

#define O_RDONLY 0
#define O_WRONLY 1
#define O_RDWR 2
#define O_APPEND 8
#define O_CREAT 0x200
#define O_TRUNC 0x400
#define O_CLOEXEC 0x1000000
#define AT_FDCWD (-2)

int open(const char *, int, ...);
int fcntl(int, int, ...);

FB_END
