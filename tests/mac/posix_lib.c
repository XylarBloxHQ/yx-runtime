int printf(const char *, ...);

extern int started;

void *malloc(unsigned long);

int value = 5;
static int order;

__attribute__((constructor)) static void one(int argc, char **argv) {
    order = argc >= 1 && argv && argv[0] ? value * 2 : 0;
}

int lib_order(void) {
    return order;
}

void *lib_malloc(void) {
    return malloc(16);
}

_Thread_local int each = 3;

int lib_each(int a) {
    return each += a;
}

void lib_call(void (*f)(void *), void *p) {
    f(p);
    __asm__ volatile("");
}
