#include "posix.h"

typedef struct FILE FILE;

FILE *fopen(const char *, const char *);
int fclose(FILE *);
ssize_t getline(char **, size_t *, FILE *);
ssize_t getdelim(char **, size_t *, int, FILE *);
int asprintf(char **, const char *, ...);
int vasprintf(char **, const char *, __builtin_va_list);
char *strdup(const char *);
char *strndup(const char *, size_t);
char *getcwd(char *, size_t);
char *realpath(const char *, char *);
char *realpath2(const char *, char *) __asm__("_realpath$DARWIN_EXTSN");
void *realloc(void *, size_t);
void *reallocf(void *, size_t);
void *malloc_default_zone(void);
void *malloc_zone_malloc(void *, size_t);
void *dlsym(void *, const char *);
void malloc_zone_free(void *, void *);
int scandir(const char *, void ***, void *, void *) __asm__("_scandir$INODE64");
int backtrace(void **, int);
int posix_memalign(void **, size_t, size_t);
char **backtrace_symbols(void **, int);
long own_live(void);
long own_made(void);
void *dispatch_get_global_queue(long, size_t);
void *dispatch_group_create(void);
void dispatch_group_async(void *, void *, void (^)(void));
long dispatch_group_wait(void *, u64);
void dispatch_release(void *);

struct info {
    int f[4];
    u32 len;
    char *name;
    void *addr;
    struct info *next;
};

int getaddrinfo(const char *, const char *, const struct info *, struct info **);
void freeaddrinfo(struct info *);

#define GIVES(x)                    \
    do {                            \
        long m_ = own_made();       \
        char *p_ = (void *)(x);     \
        OK(p_ && own_made() >= m_); \
        free(p_);                   \
    } while (0)

int main(void) {
    for (int round = 0; round < 3; round++) {
        long before = own_live();
        GIVES(strdup("a"));
        GIVES(strndup("abc", 2));
        GIVES(getcwd(0, 0));
        GIVES(getcwd(0, 4096));
        GIVES(realpath("/usr", 0));
        GIVES(realpath2("/usr", 0));
        char *s;
        asprintf(&s, "%d", 5);
        GIVES(s);
        char *l = 0;
        size_t n = 0;
        FILE *f = fopen("/etc/passwd", "r");
        OK(getline(&l, &n, f) > 0);
        l = realloc(l, 4);
        n = 4;
        OK(getline(&l, &n, f) > 4);
        fclose(f);
        GIVES(l);
        void **d;
        int k = scandir("/etc", &d, 0, 0);
        OK(k > 2);
        for (int i = 0; i < k; i++)
            free(d[i]);
        free(d);
        void *b[4];
        GIVES(backtrace_symbols(b, backtrace(b, 4)));
        GIVES(reallocf(malloc(5), 50));
        void *z = malloc_default_zone();
        void *p = malloc_zone_malloc(z, 9);
        free(p);
        p = malloc(9);
        malloc_zone_free(z, p);
        OK(dlsym((void *)-2, "malloc") == (void *)malloc);
        void (*fr)(void *) = dlsym((void *)-2, "free");
        fr(malloc(3));
        posix_memalign(&p, 64, 64);
        OK(!((size_t)p & 63));
        GIVES(p);
        struct info h = {{4, 0, 1, 0}}, *r;
        OK(getaddrinfo("127.0.0.1", "1", &h, &r) == 0);
        freeaddrinfo(r);
        void *g = dispatch_group_create();
        static _Atomic int sum;
        for (int i = 0; i < 100; i++)
            dispatch_group_async(g, dispatch_get_global_queue(0, 0), ^{
                sum += i;
                free(malloc(i));
            });
        dispatch_group_wait(g, ~0ull);
        dispatch_release(g);
        usleep(2000);
        if (round)
            OK(own_live() == before);
        if (own_live() != before)
            printf("round %d: %ld left\n", round, own_live() - before);
    }

    printf(bad ? "%d bad\n" : "own ok\n", bad);
    return bad != 0;
}
