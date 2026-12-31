int printf(const char *, ...);
void *malloc(unsigned long);
void free(void *);

extern int made;
extern int gone;

int lib_plain(void);

int main(void) {
    int a = made;
    void *p = malloc(100);
    free(p);
    int ok = made == a + 1 && gone >= 1 && lib_plain();
    printf(ok ? "swap ok\n" : "swap FAILED made %d gone %d\n", made, gone);
    return !ok;
}
