typedef decltype(sizeof 0) size_t;

namespace std {

[[noreturn]] void __throw_bad_alloc();
}

extern "C" {

void *malloc(size_t);
void free(void *);
int printf(const char *, ...);

extern int made;
extern int gone;

int atexit(void (*)(void));
}

#define NAMED(n) __asm__(n) __attribute__((visibility("hidden"), used))

extern "C" {

void *own_new(size_t n) NAMED("__Znwm");

void *own_new(size_t n) {
    if (n > size_t(1) << 40)
        std::__throw_bad_alloc();
    return malloc(n);
}

void *own_new_array(size_t n) NAMED("__Znam");

void *own_new_array(size_t n) {
    return own_new(n);
}

void own_delete(void *p) NAMED("__ZdlPv");

void own_delete(void *p) {
    free(p);
}

void own_delete_array(void *p) NAMED("__ZdaPv");

void own_delete_array(void *p) {
    free(p);
}

void own_delete_sized(void *p, size_t) NAMED("__ZdlPvm");

void own_delete_sized(void *p, size_t) {
    free(p);
}

void own_delete_array_sized(void *p, size_t) NAMED("__ZdaPvm");

void own_delete_array_sized(void *p, size_t) {
    free(p);
}
}

static int start = atexit([] {
    if (!made || made - gone > 200)
        printf("made %d gone %d\n", made, gone);
});
