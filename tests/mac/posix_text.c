#include "posix.h"

typedef __builtin_va_list va_list;

typedef struct {
    u8 *p;
    int r, w;
    short flags, file;

    struct {
        u8 *base;
        int size;
    } bf;

    int lbfsize;
} FILE;

extern FILE *__stdoutp;
extern FILE *__stderrp;
extern FILE *__stdinp;

int __srget(FILE *);
int __swbuf(int, FILE *);

static int in_getc(FILE *f) {
    return --f->r < 0 ? __srget(f) : *f->p++;
}

static int in_putc(int c, FILE *f) {
    return --f->w >= 0 || (f->w >= f->lbfsize && (char)c != '\n') ? (*f->p++ = c) : __swbuf(c, f);
}

FILE *fopen(const char *, const char *);
FILE *fdopen(int, const char *);
FILE *freopen(const char *, const char *, FILE *);
FILE *tmpfile(void);
FILE *popen(const char *, const char *);
int fclose(FILE *);
int pclose(FILE *);
int fprintf(FILE *, const char *, ...);
int fscanf(FILE *, const char *, ...);
int fputs(const char *, FILE *);
int ungetc(int, FILE *);
int feof(FILE *);
int ferror(FILE *);
int fileno(FILE *);
int fseek(FILE *, long, int);
int fflush(FILE *);
int fgetpos(FILE *, i64 *);
int fsetpos(FILE *, const i64 *);
int setvbuf(FILE *, char *, int, size_t);
int remove(const char *);
long ftell(FILE *);
size_t fread(void *, size_t, size_t, FILE *);
size_t fwrite(const void *, size_t, size_t, FILE *);
char *fgets(char *, int, FILE *);
char *fgetln(FILE *, size_t *);
ssize_t getline(char **, size_t *, FILE *);
int asprintf(char **, const char *, ...);
int sscanf(const char *, const char *, ...);
int vsnprintf(char *, size_t, const char *, va_list);
int __sprintf_chk(char *, int, size_t, const char *, ...);
int __snprintf_chk(char *, size_t, int, size_t, const char *, ...);
int snprintf_l(char *, size_t, void *, const char *, ...);
void *__memcpy_chk(void *, const void *, size_t, size_t);
size_t __strlcpy_chk(char *, const char *, size_t, size_t);
size_t strlcat(char *, const char *, size_t);
char *strdup(const char *);
char *setlocale(int, const char *);
char *getcwd(char *, size_t);
char *realpath(const char *, char *) __asm__("_realpath$DARWIN_EXTSN");
char *strnstr(const char *, const char *, size_t);

struct lconv {
    char *point;
};

struct lconv *localeconv(void);
double strtod(const char *, char **);
long strtol(const char *, char **, int);

typedef struct {
    char magic[8], encoding[32];
    void *f[2];
    int invalid;
    u32 type[256];
    int lower[256], upper[256];
} Runes;

extern Runes _DefaultRuneLocale;

int __maskrune(int, unsigned long);
int __toupper(int);
int __tolower(int);

typedef long Jump[37];

int setjmp(Jump) __attribute__((returns_twice));
int _setjmp(Jump) __attribute__((returns_twice));
int sigsetjmp(Jump, int) __attribute__((returns_twice));
void longjmp(Jump, int) __attribute__((noreturn));
void _longjmp(Jump, int) __attribute__((noreturn));
void siglongjmp(Jump, int) __attribute__((noreturn));
int sigprocmask(int, const u32 *, u32 *);

struct uc {
    int onstack;
    u32 mask;

    struct {
        void *sp;
        size_t size;
        int flags;
    } stack;
    struct uc *link;
    size_t msize;
    void *mctx;
    u8 store[1100];
};

int getcontext(struct uc *);
int swapcontext(struct uc *, struct uc *);
int setcontext(struct uc *);
void makecontext(struct uc *, void (*)(void), int, ...);
void *malloc_default_zone(void);
void *malloc_create_zone(size_t, u32);
void *malloc_zone_malloc(void *, size_t);
void *malloc_zone_calloc(void *, size_t, size_t);
void *malloc_zone_realloc(void *, void *, size_t);
void *malloc_zone_memalign(void *, size_t, size_t);
void *malloc_zone_from_ptr(const void *);
void *valloc(size_t);
void *reallocf(void *, size_t);
void *aligned_alloc(size_t, size_t);
void malloc_zone_free(void *, void *);
size_t malloc_size(const void *);
int posix_memalign(void **, size_t, size_t);
void *dlopen(const char *, int);
void *dlsym(void *, const char *);
char *dlerror(void);
int dladdr(const void *, void *);
int backtrace(void **, int);
char **backtrace_symbols(void *const *, int);
u32 arc4random(void);
u32 arc4random_uniform(u32);
void arc4random_buf(void *, size_t);
void uuid_generate(u8 *);
void uuid_unparse(const u8 *, char *);
int uuid_parse(const char *, u8 *);

struct tm {
    int f[9];
    long off;
    char *zone;
};

struct tm *gmtime_r(const long *, struct tm *);
long timegm(struct tm *);
long time(long *);
size_t strftime(char *, size_t, const char *, const struct tm *);

struct sc {
    double s, c;
};

struct sc __sincos_stret(double);
int os_log_type_enabled(void *, u8);
void *os_log_create(const char *, const char *);
void _os_log_impl(void *, void *, u8, const char *, u8 *, u32);
int unlink(const char *);
int getopt(int, char *const *, const char *);

extern char *optarg;
extern int optind;

static void stdio(void) {
    char p[200], b[200];
    const char *t = getenv("TMPDIR");
    snprintf(p, 200, "%s/fbxtext", t ? t : "/tmp");
    FILE *f = fopen(p, "w+");
    OK(f);
    OK(fprintf(f, "%d %s %.2f %c\n", 42, "word", 2.5, 'x') == 15);
    for (int i = 0; i < 300; i++)
        in_putc('a' + i % 26, f);
    in_putc('\n', f);
    OK(!ferror(f));
    OK(ftell(f) == 316);
    fseek(f, 0, 0);
    int d;
    char w[20];
    float g;
    OK(fscanf(f, "%d %19s %f", &d, w, &g) == 3 && d == 42 && !strcmp(w, "word") && g == 2.5f);
    OK(in_getc(f) == ' ' && in_getc(f) == 'x');
    OK(ungetc('y', f) == 'y' && in_getc(f) == 'y' && in_getc(f) == '\n');
    i64 at;
    OK(fgetpos(f, &at) == 0 && at == 15);
    int ok = 1;
    for (int i = 0; i < 300; i++)
        ok &= in_getc(f) == 'a' + i % 26;
    OK(ok);
    OK(in_getc(f) == '\n' && in_getc(f) == -1 && feof(f));
    fsetpos(f, &at);
    OK(!feof(f) && in_getc(f) == 'a');
    fseek(f, 0, 0);
    size_t n;
    char *l = fgetln(f, &n);
    OK(l && n == 15 && !strncmp(l, "42 word", 7));
    char *line = 0;
    size_t cap = 0;
    OK(getline(&line, &cap, f) == 301 && cap >= 302);
    free(line);
    OK(fileno(f) > 2);
    OK(fclose(f) == 0);
    f = fopen(p, "r");
    OK(fread(b, 1, 10, f) == 10 && fgets(b, 200, f) && !strcmp(b, "2.50 x\n" + 2));
    fclose(f);
    f = popen("echo piped", "r");
    OK(f && fgets(b, 200, f) && !strcmp(b, "piped\n"));
    OK(pclose(f) == 0);
    OK(remove(p) == 0);
    OK(fopen("/no/file", "r") == 0 && errno == 2);
    fputs("to stdout\n", __stdoutp);
    in_putc('.', __stdoutp);
    in_putc('\n', __stdoutp);
    fflush(__stdoutp);
    fflush(0);
    char *s;
    OK(asprintf(&s, "%s-%05d-%g-%lld-%zu", "a", 42, 1.5, 1ll << 40, (size_t)7) == 27 &&
       !strcmp(s, "a-00042-1.5-1099511627776-7"));
    free(s);
    OK(asprintf(&s, "%d%d%d%d%d%d%d%d %f %f", 1, 2, 3, 4, 5, 6, 7, 8, .5, .25) == 26 &&
       !strcmp(s, "12345678 0.500000 0.250000"));
    free(s);
    OK(__sprintf_chk(b, 0, 200, "%s %d", "chk", 9) == 5 && !strcmp(b, "chk 9"));
    OK(__snprintf_chk(b, 4, 0, 200, "%s %d %f", "chk", 9, 1.5) == 14 && !strcmp(b, "chk"));
    OK(snprintf_l(b, 200, 0, "%.3f|%d", 0.125, 3) == 7 && !strcmp(b, "0.125|3"));
    OK(__strlcpy_chk(b, "abcdef", 4, 200) == 6 && !strcmp(b, "abc"));
    OK(strlcat(b, "defgh", 6) == 8 && !strcmp(b, "abcde"));
    OK(!strcmp(strnstr("one two", "two", 7), "two") && !strnstr("one two", "two", 6));
    int a1;
    double d1;
    OK(sscanf("7;8.25", "%d;%lf", &a1, &d1) == 2 && a1 == 7 && d1 == 8.25);
}

static void letters(void) {
    OK(sizeof(Runes) >= 8 + 32 && _DefaultRuneLocale.type['A'] & 0x8000);
    int ok = 1;
    for (int c = 0; c < 128; c++) {
        u32 t = _DefaultRuneLocale.type[c];
        int up = c >= 'A' && c <= 'Z', lo = c >= 'a' && c <= 'z', di = c >= '0' && c <= '9',
            sp = c == ' ' || (c >= 9 && c <= 13),
            hx = di || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'), ct = c < 32 || c == 127,
            pr = c >= 32 && c < 127;
        ok &= !!(t & 0x8000) == up && !!(t & 0x1000) == lo && !!(t & 0x400) == di &&
              !!(t & 0x4000) == sp && !!(t & 0x10000) == hx && !!(t & 0x200) == ct &&
              !!(t & 0x40000) == pr && !!(t & 0x100) == (up || lo) &&
              !!(t & 0x2000) == (pr && !up && !lo && !di && c != ' ') &&
              !!(t & 0x800) == (pr && c != ' ');
        ok &= _DefaultRuneLocale.upper[c] == (lo ? c - 32 : c) &&
              _DefaultRuneLocale.lower[c] == (up ? c + 32 : c);
        if (!ok) {
            printf("rune %d has %x\n", c, t);
            break;
        }
    }

    OK(ok);
    OK(__toupper(0xe9) == 0xc9 || __toupper(0xe9) == 0xe9);
    OK(__maskrune('7', 0x400));
    OK(!strcmp(setlocale(0, 0), "C"));
    OK(setlocale(0, "xx") == 0);
    char *s = setlocale(1 + 1, "en_US.UTF-8");
    OK(s && !strcmp(s, "en_US.UTF-8"));
    setlocale(0, "C");
    OK(!strcmp(localeconv()->point, "."));
    OK(strtod("1.5e3x", &s) == 1500 && *s == 'x');
    OK(strtol("-0x1f", &s, 0) == -31);
    struct tm tm;
    long t = 86400 * 365;
    OK(gmtime_r(&t, &tm) && tm.f[5] == 71 && tm.f[7] == 0);
    OK(timegm(&tm) == t);
    char b[64];
    OK(strftime(b, 64, "%Y-%m-%d %H:%M:%S", &tm) == 19 && !strcmp(b, "1971-01-01 00:00:00"));
    u8 id[16], id2[16];
    uuid_generate(id);
    uuid_unparse(id, b);
    OK(strlen(b) == 36 && b[14] == '4' && uuid_parse(b, id2) == 0 && !memcmp(id, id2, 16));
    OK(arc4random_uniform(10) < 10);
    struct sc sc = __sincos_stret(0.5);
    OK(sc.s > .4794 && sc.s < .4795 && sc.c > .8775 && sc.c < .8776);
    void *log = os_log_create("org.example", "x");
    OK(log && !os_log_type_enabled(log, 2));
    char *av[] = {"p", "-a", "-b", "val", "rest", 0};
    OK(getopt(5, av, "ab:") == 'a' && getopt(5, av, "ab:") == 'b' && !strcmp(optarg, "val") &&
       getopt(5, av, "ab:") == -1 && optind == 4);
}

static __attribute__((noinline)) void deep(long *j, int n, int v) {
    volatile char pad[100];
    pad[n] = 1;
    if (n)
        deep(j, n - 1, v);
    else
        longjmp(j, v);
}

static struct uc back, fib[2];
static int steps;
static double held;

static void fiber(int a, int b, int c, int d, int e, int f, int g, int h) {
    OK(a == 1 && b == 2 && c == 3 && d == 4 && e == 5 && f == 6 && g == 7 && h == 8);
    double x = 1.5;
    for (int i = 0; i < 3; i++) {
        steps++;
        x *= 2;
        swapcontext(&fib[0], &back);
    }

    held = x;
}

static void jumps(void) {
    Jump j;
    volatile int n = 0;
    int r = _setjmp(j);
    if (r < 3) {
        n++;
        deep(j, 20, r + 1);
    }
    OK(r == 3 && n == 3);
    if ((r = setjmp(j)) == 0)
        longjmp(j, 0);
    OK(r == 1);
    u32 m = 1u << 29, cur;
    if ((r = sigsetjmp(j, 1)) == 0) {
        sigprocmask(1, &m, 0);
        siglongjmp(j, 5);
    }
    OK(r == 5);
    sigprocmask(0, 0, &cur);
    OK(!(cur & m));
    if ((r = sigsetjmp(j, 0)) == 0) {
        sigprocmask(1, &m, 0);
        siglongjmp(j, 6);
    }
    sigprocmask(2, &m, &cur);
    OK(r == 6 && (cur & m));
    memset(fib, 0, sizeof fib);
    OK(getcontext(&fib[0]) == 0);
    fib[0].stack.sp = malloc(65536);
    fib[0].stack.size = 65536;
    fib[0].link = &back;
    makecontext(&fib[0], (void (*)(void))fiber, 8, 1, 2, 3, 4, 5, 6, 7, 8);
    for (int i = 0; i < 4; i++) {
        OK(swapcontext(&back, &fib[0]) == 0);
        OK(steps == (i < 3 ? i + 1 : 3));
    }
    OK(held == 12);
    free(fib[0].stack.sp);
    u64 t0 = mach_absolute_time();
    for (int i = 0; i < 100000; i++)
        if (_setjmp(j) == 0)
            _longjmp(j, 1);
    printf("jump there and back %.1f ns\n", (mach_absolute_time() - t0) / 1e5);
}

int started = 1;

static void in_lib(void *p) {
    void *b[20];
    int n = backtrace(b, 20);
    OK(n >= 3);
    char **s = backtrace_symbols(b, n);
    OK(strstr(s[1], "libposix") && strstr(s[1], "lib_call"));
    free(s);
    *(int *)p = n;
}

static void *thread_each(void *p) {
    return (void *)(long)((int (*)(int))p)(1);
}

static void memory(void) {
    void *z = malloc_default_zone();
    OK(z);
    char *p = malloc_zone_malloc(z, 100);
    OK(p && malloc_size(p) >= 100);
    p = malloc_zone_realloc(z, p, 5000);
    OK(p && malloc_zone_from_ptr(p));
    malloc_zone_free(z, p);
    p = malloc_zone_memalign(z, 4096, 100);
    OK(p && !((size_t)p & 4095));
    free(p);
    p = malloc_zone_calloc(z, 10, 10);
    OK(p && !p[99]);
    free(p);
    p = valloc(10);
    OK(!((size_t)p & 4095));
    free(p);
    OK(posix_memalign((void **)&p, 256, 10) == 0 && !((size_t)p & 255));
    free(p);
    p = realpath("/usr/../etc", 0);
    OK(p && !strcmp(p, "/etc"));
    free(p);
    p = getcwd(0, 0);
    OK(p && p[0] == '/');
    free(p);
    p = strdup("copy");
    OK(!strcmp(p, "copy"));
    free(p);
    z = malloc_create_zone(0, 0);
    OK(z);
    p = malloc_zone_malloc(z, 10);
    OK(p);
    malloc_zone_free(z, p);
    void *h = dlopen("@executable_path/libposix.dylib", 2);
    if (!h)
        printf("%s\n", dlerror());
    OK(h);
    if (!h)
        return;
    int (*order)(void) = dlsym(h, "lib_order");
    OK(order && order() == 10);
    OK(*(int *)dlsym(h, "value") == 5);
    OK(dlsym(h, "nothing") == 0 && strstr(dlerror(), "nothing"));
    OK(dlerror() == 0);
    OK(dlopen("@executable_path/libposix.dylib", 2) == h);
    int (*each)(int) = dlsym(h, "lib_each");
    OK(each(4) == 7 && each(0) == 7);
    Thread t;
    void *r;
    pthread_create(&t, 0, thread_each, each);
    pthread_join(t, &r);
    OK((long)r == 4);
    int n = 0;
    ((void (*)(void (*)(void *), void *))dlsym(h, "lib_call"))(in_lib, &n);
    OK(n);

    struct {
        char *file;
        void *base;
        char *name;
        void *at;
    } i;

    OK(dladdr(order, &i) && strstr(i.file, "libposix") && !strcmp(i.name, "lib_order") &&
       i.at == order);
    void *gl = dlopen("/System/Library/Frameworks/OpenGL.framework/Versions/Current/OpenGL", 1);
    OK(gl && !dlsym(gl, "glNoSuchThing"));
    OK(!dlopen("/no/such.dylib", 1) && strstr(dlerror(), "such"));
    void *(*mal)(size_t) = dlsym((void *)-2, "malloc");
    OK(mal == malloc);
    OK(dlsym((void *)-2, "started") == &started || dlsym((void *)-5, "started") == &started);
    OK(!dlopen("/System/Library/PrivateFrameworks/Fake.framework/Fake", 1));
    void *sys = dlopen("/usr/lib/libSystem.B.dylib", 1);
    OK(sys && dlsym(sys, "getpid"));
}

int main(void) {
    stdio();
    printf("letters\n");
    letters();
    printf("jumps\n");
    jumps();
    printf("memory\n");
    memory();
    printf(bad ? "%d bad\n" : "text ok\n", bad);
    return bad != 0;
}
