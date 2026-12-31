#pragma once

#include "_base.h"

FB_BEGIN typedef int nl_langitem;

char *nl_langinfo(int);
char *nl_langinfo_l(int, locale_t);

FB_END
