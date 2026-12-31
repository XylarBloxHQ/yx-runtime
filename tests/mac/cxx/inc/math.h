#pragma once

#include "_base.h"

FB_BEGIN

#define NAN __builtin_nanf("")
#define INFINITY __builtin_inff()
#define HUGE_VAL __builtin_huge_val()
#define HUGE_VALF __builtin_huge_valf()
#define HUGE_VALL __builtin_huge_vall()
#define FP_NAN 1
#define FP_INFINITE 2
#define FP_ZERO 3
#define FP_NORMAL 4
#define FP_SUBNORMAL 5
#define FP_ILOGB0 (-2147483647 - 1)
#define FP_ILOGBNAN (-2147483647 - 1)
#define MATH_ERRNO 1
#define MATH_ERREXCEPT 2
#define math_errhandling 2

typedef float float_t;
typedef double double_t;

#define F1(n)          \
    double n(double);  \
    float n##f(float); \
    long double n##l(long double);

#define F2(n)                 \
    double n(double, double); \
    float n##f(float, float); \
    long double n##l(long double, long double);

F1(acos)
F1(asin)
F1(atan)
F2(atan2)
F1(cos)
F1(sin)
F1(tan)
F1(acosh)
F1(asinh)
F1(atanh)
F1(cosh)
F1(sinh)
F1(tanh)
F1(exp)
F1(exp2)
F1(expm1)
F1(log)
F1(log10)
F1(log2)
F1(log1p)
F1(logb)
F1(fabs)
F1(cbrt)
F2(hypot)
F2(pow)
F1(sqrt)
F1(erf)
F1(erfc)
F1(lgamma)
F1(tgamma)
F1(ceil)
F1(floor)
F1(nearbyint)
F1(rint)
F1(round)
F1(trunc)
F2(fmod)
F2(remainder)
F2(copysign)
F2(nextafter)
F2(fdim)
F2(fmax)
F2(fmin)

#define FX(R, n)   \
    R n(double);   \
    R n##f(float); \
    R n##l(long double);
FX(int, ilogb)
FX(long, lrint)
FX(long, lround)
FX(long long, llrint)
FX(long long, llround)
double frexp(double, int *);

float frexpf(float, int *);
long double frexpl(long double, int *);
double ldexp(double, int);
float ldexpf(float, int);
long double ldexpl(long double, int);
double scalbn(double, int);
float scalbnf(float, int);
long double scalbnl(long double, int);
double scalbln(double, long);
float scalblnf(float, long);
long double scalblnl(long double, long);
double modf(double, double *);
float modff(float, float *);
long double modfl(long double, long double *);
double fma(double, double, double);
float fmaf(float, float, float);
long double fmal(long double, long double, long double);
double nexttoward(double, long double);
float nexttowardf(float, long double);
long double nexttowardl(long double, long double);
double remquo(double, double, int *);
float remquof(float, float, int *);
long double remquol(long double, long double, int *);
double nan(const char *);
float nanf(const char *);
long double nanl(const char *);

#undef F1
#undef F2
#undef FX

FB_END
