#pragma once

#include "_base.h"

FB_BEGIN

typedef unsigned short fexcept_t;

typedef struct {
    unsigned short c, s;
    unsigned m;
    char r[8];
} fenv_t;

int fegetround(void);
int fesetround(int);

FB_END
