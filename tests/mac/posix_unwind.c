#include "posix.h"

typedef struct {
    u64 class;
    void (*gone)(int, void *);
    u64 mine[2];
} __attribute__((aligned(16))) Exc;

typedef void (*Fn)(void *);

int _Unwind_RaiseException(Exc *);
int _Unwind_ForcedUnwind(Exc *, void *, void *);
int _Unwind_Backtrace(int (*)(void *, void *), void *);
int _Unwind_Resume_or_Rethrow(Exc *);
void _Unwind_Resume(Exc *);
void _Unwind_DeleteException(Exc *);
void _Unwind_SetGR(void *, int, u64);
void _Unwind_SetIP(void *, u64);
u64 _Unwind_GetGR(void *, int);
u64 _Unwind_GetIP(void *);
u64 _Unwind_GetIPInfo(void *, int *);
u64 _Unwind_GetCFA(void *);
u64 _Unwind_GetRegionStart(void *);
u64 _Unwind_GetLanguageSpecificData(void *);
void *_Unwind_FindEnclosingFunction(void *);
void __register_frame(const void *);
void __deregister_frame(const void *);

typedef long Jump[37];

int _setjmp(Jump) __attribute__((returns_twice));
void _longjmp(Jump, int) __attribute__((noreturn));
void (*signal(int, void (*)(int)))(int);
int raise(int);
int pthread_once(void *, void (*)(void));
void qsort(void *, size_t, size_t, int (*)(const void *, const void *));
void dispatch_sync_f(void *, void *, Fn);
void *dispatch_queue_create(const char *, void *);
void *mmap(void *, size_t, int, int, int, i64);
void sys_icache_invalidate(void *, size_t);

int cleanups;
static _Atomic int deleted;

int pers(int version, int act, u64 class, Exc *e, void *c) {
    int *l = (int *)_Unwind_GetLanguageSpecificData(c);
    u64 at = _Unwind_GetIP(c) - 1 - _Unwind_GetRegionStart(c);
    if (version != 1 || !l || at >= l[0])
        return 8;
    if (act & 1)
        return l[1] == 1 ? 6 : 8;
    if (l[1] == 1 && !(act & 4))
        return 8;
    _Unwind_SetGR(c, 0, (u64)e);
    _Unwind_SetGR(c, 1, l[1]);
    _Unwind_SetIP(c, _Unwind_GetRegionStart(c) + l[0]);
    return 7;
}

#ifdef __aarch64__
#include "unwind_arm64.h"
#else
#include "unwind_x86_64.h"
#endif

Exc *try_call(Fn, void *);
Exc *try_args(Fn, void *);
void with_cleanup(Fn, void *);
int keeps(Exc *(*)(Fn, void *), Fn, void *);
void s0(Fn, void *);
void s1(Fn, void *);
void s2(Fn, void *);
void s3(Fn, void *);
void s4(Fn, void *);
void s5(Fn, void *);
void s6(Fn, void *);
void s7(Fn, void *);
void s8(Fn, void *);
void s9(Fn, void *);
void s10(Fn, void *);
void s11(Fn, void *);
void s12(Fn, void *);

static void (*const shape[])(Fn, void *) = {s0, s1, s2, s3, s4, s5, s6, s7, s8, s9, s10, s11, s12};
static __thread Exc exc;

static void gone(int why, void *e) {
    deleted += why;
}

static __attribute__((noinline)) void throw_(void *p) {
    exc = (Exc){0x4642ull, gone};
    int r = _Unwind_RaiseException(&exc);
    *(int *)p = r;
}

static void unreachable(void *p) {
    printf("FAIL: this must not go on\n");
    _exit(3);
}

struct chain {
    int n;
    const int *k;
    int left;
    void *end;
};

static void next(void *p) {
    struct chain *c = p;
    if (!c->left)
        throw_(p);
    else {
        int k = c->k[--c->left];
        if (k == 100)
            with_cleanup(next, p);
        else
            shape[k](next, p);
    }

    unreachable(0);
}

int dladdr(const void *, void *);

struct trace {
    u64 start[64], cfa[64];
    int n, exact;
};

static int step(void *c, void *p) {
    struct trace *t = p;
    int e = 0;
    _Unwind_GetIPInfo(c, &e);
    if (e)
        t->exact = t->n;
    if (t->n < 64) {
        struct {
            void *file, *base, *name, *at;
        } d = {0};

        dladdr((void *)(_Unwind_GetIP(c) - 1), &d);
        t->start[t->n] = (u64)d.at;
        t->cfa[t->n++] = _Unwind_GetCFA(c);
    }

    return 0;
}

static struct trace tr;
static Jump out;

__attribute__((noinline)) void look(void *p) {
    tr.n = 0;
    tr.exact = -1;
    int r = _Unwind_Backtrace(step, &tr);
    OK(r == 5);
    if (p)
        _longjmp(out, 1);
}

static int has(void *f) {
    for (int i = 0; i < tr.n; i++)
        if (tr.start[i] == (u64)f)
            return i + 1;
    return 0;
}

void on(int s) {
    look(0);
    __asm__ volatile("");
}

__attribute__((noinline)) void interrupted(void *p) {
    raise(30);
    __asm__ volatile("");
}

void in_shape(void *p) {
    shape[3](look, p);
    __asm__ volatile("");
}

static int cmp(const void *a, const void *b) {
    with_cleanup(throw_, (void *)a);
    return 0;
}

static void sorts(void *p) {
    int v[4] = {4, 3, 2, 1};
    qsort(v, 4, 4, cmp);
    unreachable(0);
}

static int rest;

static void once_body(void) {
    throw_(&rest);
}

static void once(void *p) {
    long o[2] = {0x30B1BCBA};
    pthread_once(o, once_body);
    unreachable(0);
}

static void queue(void *p) {
    dispatch_sync_f(dispatch_queue_create("x", 0), p, throw_);
    unreachable(0);
}

static int frames, ends;

static int stop(int v, int act, u64 class, Exc *e, void *c, void *arg) {
    frames++;
    if (act & 16) {
        ends++;
        _longjmp(out, 7);
    }
    OK((act & 10) == 10 && arg == &ends);
    return 0;
}

static void force(void *p) {
    exc = (Exc){1};
    _Unwind_ForcedUnwind(&exc, stop, &ends);
    unreachable(0);
}

static Exc *inner;

static void again(void *p) {
    inner = try_call(throw_, p);
    _Unwind_Resume_or_Rethrow(inner);
    unreachable(0);
}

static void fast(void *p) {
    exc.class = 1;
    exc.mine[0] = 0;
    _Unwind_RaiseException(&exc);
}

static void deeper(void *p) {
    long n = (long)p;
    if (n)
        deeper((void *)(n - 1));
    else
        fast(0);
    __asm__ volatile("");
}

static void *hammer(void *p) {
    long good = 0;
    for (int i = 0; i < 20000; i++)
        good += try_call(deeper, (void *)(long)(i % 12)) == &exc;
    return (void *)good;
}

int main(void) {
    int r = 0;
    for (int i = 0; i < 13; i++) {
        struct chain c = {1, &i, 1};
        int bad_regs = keeps(try_call, next, &c);
        if (bad_regs)
            printf("shape %d: %d registers\n", i, bad_regs);
        OK(!bad_regs);
    }

    int all[40];
    for (int i = 0; i < 40; i++)
        all[i] = i % 14 == 13 ? 100 : i % 14;
    struct chain c = {40, all, 40};
    cleanups = 0;
    OK(keeps(try_call, next, &c) == 0);
    OK(cleanups == 2);
    c.left = 40;
    OK(keeps(try_args, next, &c) == 0);
    Exc *e = try_call(throw_, &r);
    OK(e == &exc && e->class == 0x4642);
    _Unwind_DeleteException(e);
    OK(deleted == 1);
    throw_(&r);
    OK(r == 5);
    cleanups = 0;
    OK(try_call(sorts, 0) && cleanups == 1);
    OK(try_call(once, 0));
    OK(try_call(queue, 0));
    OK(try_call(again, &r) == &exc && inner == &exc);
    cleanups = 0;
    if (!(r = _setjmp(out)))
        with_cleanup(force, 0);
    OK(r == 7 && ends == 1 && frames >= 4 && cleanups == 1);
    look(0);
    OK(has(look) == 1 && has(main) == 2 && tr.n > 3);
    if (!_setjmp(out))
        shape[7](in_shape, &r);
    OK(has(look) == 1 && has(s3) == 2 && has(in_shape) == 3 && has(s7) == 4 && has(main) == 5);
    int up = 1;
    for (int i = 1; i < tr.n; i++)
        up &= tr.cfa[i] > tr.cfa[i - 1] || (i == tr.n - 1 && tr.cfa[i] == tr.cfa[i - 1]);
    OK(up);
    signal(30, on);
    interrupted(0);
    OK(has(on) == 2 && has(interrupted) > 3 && has(main) == has(interrupted) + 1 && tr.exact > 2);
    OK(_Unwind_FindEnclosingFunction((char *)s7 + 5) == s7);

    u8 *m = mmap(0, 4096, 7, 0x1002, -1, 0);
    size_t size = sizeof made_code - 1;
    memcpy(m, made_code, size);
    sys_icache_invalidate(m, size);
    Fn made = (Fn)m;
    u8 *t = m + 256;
    *(u32 *)t = 20;
    memcpy(t + 4, made_table, 20);
    u8 *f = t + 24;
    *(u32 *)f = 28;
    *(u32 *)(f + 4) = f + 4 - t;
    *(u64 *)(f + 8) = (u64)m;
    *(u64 *)(f + 16) = size;
    memcpy(f + 24, made_steps, sizeof made_steps - 1);
    r = 0;
    made = (Fn)m;
    ((void (*)(Fn, void *))made)(throw_, &r);
    OK(r == 5);
    __register_frame(f);
    r = 0;

    struct {
        void *f, *p;
    } both;

    (void)both;
    extern Exc *try_two(void *, Fn, void *);
    OK(try_two(m, throw_, &r) == &exc && r == 0);
    __deregister_frame(f);
    ((void (*)(Fn, void *))made)(throw_, &r);
    OK(r == 5);
    for (int d = 0; d <= 20; d += 10) {
        u64 t0 = mach_absolute_time();
        for (int i = 0; i < 100000; i++)
            try_call(deeper, (void *)(long)d);
        printf("throw and catch over %d functions %llu ns\n", d + 2,
               (mach_absolute_time() - t0) / 100000);
    }

    Thread th[8];
    void *g;
    for (int i = 0; i < 8; i++)
        pthread_create(th + i, 0, hammer, 0);
    for (int i = 0; i < 8; i++) {
        pthread_join(th[i], &g);
        OK((long)g == 20000);
    }
    printf(bad ? "%d bad\n" : "unwind ok\n", bad);
    return bad != 0;
}

struct two {
    void (*f)(Fn, void *);
    Fn g;
    void *p;
};

static void call_two(void *p) {
    struct two *t = p;
    t->f(t->g, t->p);
    unreachable(0);
}

Exc *try_two(void *f, Fn g, void *p) {
    struct two t = {f, g, p};
    return try_call(call_two, &t);
}
