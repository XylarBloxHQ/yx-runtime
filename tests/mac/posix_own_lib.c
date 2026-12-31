typedef unsigned long size_t;

void *malloc(size_t);
void *calloc(size_t, size_t);
void *realloc(void *, size_t);
void *reallocf(void *, size_t);
void *valloc(size_t);
void *aligned_alloc(size_t, size_t);
void *malloc_default_zone(void);
void *malloc_zone_malloc(void *, size_t);
void free(void *);
void malloc_zone_free(void *, void *);
size_t malloc_size(const void *);
int posix_memalign(void **, size_t, size_t);
void *memcpy(void *, const void *, size_t);
void *memset(void *, int, size_t);
char *strdup(const char *);
size_t strlen(const char *);

_Atomic long live;
_Atomic long made;

static void *make(size_t a, size_t n) {
    if (a < 32)
        a = 32;
    char *p = malloc(n + 2 * a);
    char *q = (char *)(((size_t)p + 2 * a - 1) & ~(a - 1));
    if (q - p < 24)
        q += a;
    ((size_t *)q)[-1] = 0x5afeull << 32;
    ((size_t *)q)[-2] = n;
    ((char **)q)[-3] = p;
    live++;
    made++;
    return q;
}

static void check(const void *p) {
    if (((size_t *)p)[-1] != 0x5afeull << 32)
        __builtin_trap();
}

static void *o_malloc(size_t n) {
    return make(16, n);
}

static void o_free(void *p) {
    if (!p)
        return;
    check(p);
    ((size_t *)p)[-1] = 0;
    live--;
    free(((char **)p)[-3]);
}

static void *o_calloc(size_t a, size_t b) {
    return memset(make(16, a * b), 0, a * b);
}

static size_t o_size(const void *p) {
    if (!p)
        return 0;
    check(p);
    return ((size_t *)p)[-2];
}

static void *o_realloc(void *p, size_t n) {
    void *q = make(16, n);
    if (p) {
        size_t k = o_size(p);
        memcpy(q, p, k < n ? k : n);
        o_free(p);
    }

    return q;
}

static int o_memalign(void **o, size_t a, size_t n) {
    *o = make(a, n);
    return 0;
}

static void *o_aligned(size_t a, size_t n) {
    return make(a, n);
}

static void *o_valloc(size_t n) {
    return make(4096, n);
}

static void *o_zmalloc(void *z, size_t n) {
    return make(16, n);
}

static void o_zfree(void *z, void *p) {
    o_free(p);
}

__attribute__((used, section("__DATA,__interpose"))) static struct {
    const void *new_, *old;
} pairs[] = {{o_malloc, malloc},         {o_free, free},        {o_calloc, calloc},
             {o_realloc, realloc},       {o_size, malloc_size}, {o_memalign, posix_memalign},
             {o_aligned, aligned_alloc}, {o_valloc, valloc},    {o_zmalloc, malloc_zone_malloc},
             {o_zfree, malloc_zone_free}};

long own_live(void) {
    return live;
}

long own_made(void) {
    return made;
}
