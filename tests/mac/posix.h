typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned u32;
typedef unsigned long long u64;
typedef long long i64;
typedef unsigned long size_t;
typedef long ssize_t;

int printf(const char *, ...);
int snprintf(char *, size_t, const char *, ...);
int strcmp(const char *, const char *);
int strncmp(const char *, const char *, size_t);
size_t strlen(const char *);
void *memset(void *, int, size_t);
int memcmp(const void *, const void *, size_t);
void *memcpy(void *, const void *, size_t);
char *strstr(const char *, const char *);
void *malloc(size_t);
void *calloc(size_t, size_t);
void free(void *);
int usleep(u32);
int *__error(void);
char *getenv(const char *);
int setenv(const char *, const char *, int);
void exit(int);
void _exit(int);
int atoi(const char *);

typedef struct {
    long opaque[8];
} Mutex;

typedef void *Thread;

int pthread_create(Thread *, const void *, void *(*)(void *), void *);
int pthread_join(Thread, void **);

typedef struct {
    i64 s, ns;
} Time;

static _Atomic int bad;

#define errno (*__error())

#define OK(c)                                                                     \
    do {                                                                          \
        if (!(c)) {                                                               \
            bad++;                                                                \
            printf("FAIL %s:%d: %s (errno %d)\n", __FILE__, __LINE__, #c, errno); \
        }                                                                         \
    } while (0)

u64 mach_absolute_time(void);

#define MS 1000000ull
