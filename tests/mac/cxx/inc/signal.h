#pragma once

#include "_base.h"

FB_BEGIN

typedef int sig_atomic_t;

void (*signal(int, void (*)(int)))(int);
int raise(int);

FB_END
