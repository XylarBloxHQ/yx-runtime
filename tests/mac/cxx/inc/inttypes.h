#pragma once

#include "_base.h"

FB_BEGIN

#include <stdint.h>

typedef struct {
    intmax_t quot, rem;
} imaxdiv_t;

#define PRId64 "lld"
#define PRIu64 "llu"
#define PRIx64 "llx"

intmax_t imaxabs(intmax_t);
imaxdiv_t imaxdiv(intmax_t, intmax_t);
intmax_t strtoimax(const char *, char **, int);
uintmax_t strtoumax(const char *, char **, int);
intmax_t wcstoimax(const wchar_t *, wchar_t **, int);
uintmax_t wcstoumax(const wchar_t *, wchar_t **, int);

FB_END
