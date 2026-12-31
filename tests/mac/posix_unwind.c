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

__asm__(
    ".text\n"
    ".macro HEAD name\n"
    " .globl \\name\n"
    " .p2align 4\n"
    "\\name:\n"
    " .cfi_startproc\n"
    ".endm\n"
    ".macro BASE\n"
    " pushq %rbp\n"
    " .cfi_def_cfa_offset 16\n"
    " .cfi_offset %rbp, -16\n"
    " movq %rsp, %rbp\n"
    " .cfi_def_cfa_register %rbp\n"
    ".endm\n"
    ".macro CALL\n"
    " movq %rdi, %rax\n"
    " movq %rsi, %rdi\n"
    " callq *%rax\n"
    ".endm\n"

    "HEAD _try_call\n"
    " .cfi_personality 155, _pers\n"
    " .cfi_lsda 16, GCC_except_table1\n"
    " BASE\n"
    " subq $16, %rsp\n"
    " CALL\n"
    " xorl %eax, %eax\n"
    "Lo1: addq $16, %rsp\n"
    " popq %rbp\n"
    " retq\n"
    "La1: cmpl $1, %edx\n"
    " je Lo1\n"
    " ud2\n"
    " .cfi_endproc\n"

    "HEAD _try_args\n"
    " .cfi_personality 155, _pers\n"
    " .cfi_lsda 16, GCC_except_table2\n"
    " BASE\n"
    " pushq %rbx\n"
    " .cfi_offset %rbx, -24\n"
    " pushq %rax\n"
    " movq %rsp, %rbx\n"
    " .cfi_escape 0x2e, 0x20\n"
    " subq $32, %rsp\n"
    " CALL\n"
    " ud2\n"
    "La2: cmpq %rsp, %rbx\n"
    " je 1f\n"
    " ud2\n"
    "1: popq %rcx\n"
    " popq %rbx\n"
    " popq %rbp\n"
    " retq\n"
    " .cfi_endproc\n"
    "HEAD _with_cleanup\n"
    " .cfi_personality 155, _pers\n"
    " .cfi_lsda 16, GCC_except_table3\n"
    " BASE\n"
    " CALL\n"
    " popq %rbp\n"
    " retq\n"
    "La3: movq %rax, %rdi\n"
    " lock incl _cleanups(%rip)\n"
    " callq __Unwind_Resume\n"
    " ud2\n"
    " .cfi_endproc\n"

    ".macro OFFSETS k, r, rest:vararg\n"
    " .ifnb \\rest\n"
    " OFFSETS (\\k + 8), \\rest\n"
    " .endif\n"
    " .ifnb \\r\n"
    " .cfi_offset %\\r, -(\\k)\n"
    " .endif\n"
    ".endm\n"
    ".macro SHAPE name, size, regs:vararg\n"
    " HEAD \\name\n"
    " .set off, 8\n"
    " .irp r, \\regs\n"
    " pushq %\\r\n"
    " .set off, off + 8\n"
    " .cfi_def_cfa_offset off\n"
    " .endr\n"
    " .if \\size\n"
    " subq $\\size, %rsp\n"
    " .cfi_def_cfa_offset off + \\size\n"
    " .endif\n"
    " OFFSETS 16, \\regs\n"
    " .irp r, \\regs\n"
    " movq $-7, %\\r\n"
    " .endr\n"
    " CALL\n"
    " ud2\n"
    " .cfi_endproc\n"
    " .endm\n"
    "SHAPE _s0, 8\n"
    " SHAPE _s1, 0, rbx\n"
    " SHAPE _s2, 8, r14, rbx\n"
    " SHAPE _s3, 32, r15, r12, rbx\n"
    " SHAPE _s4, 24, r12, r15, rbx, r13\n"
    " SHAPE _s5, 16, rbp, r15, r14, r12, rbx\n"
    " SHAPE _s6, 8, rbp, r15, r14, r13, r12, rbx\n"
    " SHAPE _s7, 40, rbx, r12, r13, r14, r15, rbp\n"
    " SHAPE _s8, 4104, r14, rbx\n"
    " SHAPE _s9, 5000, rbp, r15, r14, r13, r12, rbx\n"
    " SHAPE _s10, 2040\n"
    "HEAD _s11\n"
    " BASE\n"
    " pushq %r15\n"
    " pushq %r14\n"
    " pushq %r12\n"
    " pushq %rbx\n"
    " .cfi_offset %rbx, -48\n"
    " .cfi_offset %r12, -40\n"
    " .cfi_offset %r14, -32\n"
    " .cfi_offset %r15, -24\n"
    " movq $5, %rbx\n"
    " movq $5, %r12\n"
    " movq $5, %r14\n"
    " movq $5, %r15\n"
    " CALL\n"
    " ud2\n"
    " .cfi_endproc\n"

    "HEAD _s12\n"
    " .cfi_escape 0x2e, 0\n"
    " pushq %rbx\n"
    " .cfi_def_cfa_offset 16\n"
    " subq $24, %rsp\n"
    " .cfi_def_cfa_offset 40\n"
    " pushq %r13\n"
    " .cfi_def_cfa_offset 48\n"
    " .cfi_offset %rbx, -16\n"
    " .cfi_offset %r13, -48\n"
    " movq $6, %rbx\n"
    " movq $6, %r13\n"
    " CALL\n"
    " ud2\n"
    " .cfi_endproc\n"

    "HEAD _keeps\n"
    " pushq %rbp\n"
    " pushq %rbx\n"
    " pushq %r12\n"
    " pushq %r13\n"
    " pushq %r14\n"
    " pushq %r15\n"
    " subq $8, %rsp\n"
    " movq %rdi, %rax\n"
    " movq %rsi, %rdi\n"
    " movq %rdx, %rsi\n"
    " movq $11, %rbx\n"
    " movq $12, %r12\n"
    " movq $13, %r13\n"
    " movq $14, %r14\n"
    " movq $15, %r15\n"
    " movq $16, %rbp\n"
    " callq *%rax\n"
    " xorl %ecx, %ecx\n"
    " cmpq $11, %rbx\n"
    " setne %cl\n"
    " movl %ecx, %edx\n"
    " cmpq $12, %r12\n"
    " setne %cl\n"
    " addl %ecx, %edx\n"
    " cmpq $13, %r13\n"
    " setne %cl\n"
    " addl %ecx, %edx\n"
    " cmpq $14, %r14\n"
    " setne %cl\n"
    " addl %ecx, %edx\n"
    " cmpq $15, %r15\n"
    " setne %cl\n"
    " addl %ecx, %edx\n"
    " cmpq $16, %rbp\n"
    " setne %cl\n"
    " addl %ecx, %edx\n"
    " testq %rax, %rax\n"
    " sete %cl\n"
    " addl %ecx, %edx\n"
    " movl %edx, %eax\n"
    " addq $8, %rsp\n"
    " popq %r15\n"
    " popq %r14\n"
    " popq %r13\n"
    " popq %r12\n"
    " popq %rbx\n"
    " popq %rbp\n"
    " retq\n"
    " .cfi_endproc\n"
    ".section __TEXT,__gcc_except_tab\n"
    " .p2align 2\n"
    "GCC_except_table1: .long La1 - _try_call, 1\n"
    "GCC_except_table2: .long La2 - _try_args, 1\n"
    "GCC_except_table3: .long La3 - _with_cleanup, 2\n"
    " .text\n");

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
        up &= tr.cfa[i] > tr.cfa[i - 1];
    OK(up);
    signal(30, on);
    interrupted(0);
    OK(has(on) == 2 && has(interrupted) > 3 && has(main) == has(interrupted) + 1 && tr.exact > 2);
    OK(_Unwind_FindEnclosingFunction((char *)s7 + 5) == s7);

    u8 *m = mmap(0, 4096, 7, 0x1002, -1, 0);
    memcpy(m, "\x55\x48\x89\xe5\x48\x89\xf8\x48\x89\xf7\xff\xd0\x5d\xc3", 14);
    Fn made = (Fn)m;
    u8 *t = m + 256;
    *(u32 *)t = 20;
    memcpy(t + 4, "\0\0\0\0\1\0\1\x78\x10\x0c\7\x08\x90\1\0\0\0\0\0\0", 20);
    u8 *f = t + 24;
    *(u32 *)f = 28;
    *(u32 *)(f + 4) = f + 4 - t;
    *(u64 *)(f + 8) = (u64)m;
    *(u64 *)(f + 16) = 14;
    memcpy(f + 24, "\x41\x0e\x10\x86\2\x43\x0d\6", 8);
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
