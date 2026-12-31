void *malloc(unsigned long);
void free(void *);
void *calloc(unsigned long, unsigned long);
void *realloc(void *, unsigned long);

int made;
int gone;

static void *my_malloc(unsigned long n) {
    char *p = malloc(n + 16);
    if (!p)
        return p;
    made++;
    *(unsigned long *)p = 0x5afe;
    return p + 16;
}

static void my_free(void *p) {
    if (!p)
        return;
    char *q = (char *)p - 16;
    if (*(unsigned long *)q != 0x5afe)
        __builtin_trap();
    *(unsigned long *)q = 0;
    gone++;
    free(q);
}

static void *my_realloc(void *p, unsigned long n) {
    if (!p)
        return my_malloc(n);
    char *q = (char *)p - 16;
    if (*(unsigned long *)q != 0x5afe)
        __builtin_trap();
    q = realloc(q, n + 16);
    return q ? q + 16 : q;
}

__attribute__((used, section("__DATA,__interpose"))) static struct {
    const void *new_, *old;
} pairs[] = {{my_malloc, malloc}, {my_free, free}, {my_realloc, realloc}};

int lib_plain(void) {
    int before = made;
    void *p = malloc(8);
    free(p);
    return made == before;
}
