typedef unsigned long size_t;

int printf(const char *, ...);
int snprintf(char *, size_t, const char *, ...);
void *malloc(size_t);
void free(void *);
size_t strlen(const char *);
void qsort(void *, size_t, size_t, int (*)(const void *, const void *));

extern struct __sFILE *__stdoutp;
extern struct __sFILE *__stderrp;

int fprintf(struct __sFILE *, const char *, ...);
int fflush(struct __sFILE *);

typedef struct {
    long sig;
    char o[56];
} mutex;

typedef struct {
    long sig;
    char o[40];
} cond;

int pthread_mutex_lock(mutex *);
int pthread_mutex_unlock(mutex *);
int pthread_cond_wait(cond *, mutex *);
int pthread_cond_broadcast(cond *);
int pthread_create(void **, void *, void *(*)(void *), void *);
int pthread_join(void *, void **);
int open(const char *, int, ...);
int close(int);
int unlink(const char *);
long read(int, void *, size_t);
long write(int, const void *, size_t);
int *__error(void);

struct st {
    int dev;
    unsigned short mode, nlink;
    unsigned long ino;
    unsigned uid, gid;
    int rdev;
    long t[8];
    long size;
    long blocks;
    int blksize, flags, gen, sp;
    long q[2];
};

int stat64(const char *, struct st *) __asm("_stat$INODE64");

static mutex m = {0x32AAABA7};
static cond c = {0x3CB0B1BB};
static int total, done;
static _Thread_local int tls = 7;
static int from_init;

__attribute__((constructor)) static void init(int argc) {
    from_init = argc + 40;
}

static int cmp(const void *a, const void *b) {
    return *(int *)a - *(int *)b;
}

static void *work(void *p) {
    tls += (int)(long)p;
    for (int i = 0; i < 20000; i++) {
        pthread_mutex_lock(&m);
        total++;
        pthread_mutex_unlock(&m);
    }

    pthread_mutex_lock(&m);
    done++;
    pthread_cond_broadcast(&c);
    pthread_mutex_unlock(&m);
    return (void *)(long)tls;
}

int main(int argc, char **argv, char **envp, char **apple) {
    printf("args %d %s init %d\n", argc, argc > 1 ? argv[1] : "-", from_init);
    int v[] = {5, 3, 9, 1};
    qsort(v, 4, 4, cmp);
    printf("sorted %d %d %d %d %.3f\n", v[0], v[1], v[2], v[3], 2.5);
    void *t[4], *r;
    for (long i = 0; i < 4; i++)
        pthread_create(&t[i], 0, work, (void *)i);
    pthread_mutex_lock(&m);
    while (done < 4)
        pthread_cond_wait(&c, &m);
    pthread_mutex_unlock(&m);
    long s = 0;
    for (int i = 0; i < 4; i++) {
        pthread_join(t[i], &r);
        s += (long)r;
    }
    printf("threads %d tls %ld main %d\n", total, s, tls);
    int f = open("/tmp/yx_mac", 0x601, 0644);
    write(f, "hello mac", 9);
    close(f);
    struct st st;
    int e = stat64("/tmp/yx_mac", &st);
    printf("file %d size %ld dir %d\n", e, st.size, (st.mode & 0xf000) == 0x4000);
    unlink("/tmp/yx_mac");
    e = open("/nope/x", 0);
    printf("missing %d errno %d\n", e, *__error());
    char b[8];
    int n = snprintf(b, 8, "%s", "truncated text");
    fprintf(__stdoutp, "cut %s %d\n", b, n);
    fflush(__stdoutp);
    return 6;
}
