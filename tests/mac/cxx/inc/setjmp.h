#pragma once

#include "_base.h"

FB_BEGIN

typedef int jmp_buf[37];

int setjmp(jmp_buf);
void longjmp(jmp_buf, int) __attribute__((noreturn));

FB_END
