#include "posix.h"

int open(const char *, int, ...);
int close(int);
int pipe(int *);
int unlink(const char *);
int mkdir(const char *, int);
int rmdir(const char *);
int fcntl(int, int, ...);
int ioctl(int, unsigned long, ...);
int ftruncate(int, i64);
int kill(int, int);
int getpid(void);
int fork(void);
int waitpid(int, int *, int);
int isatty(int);
ssize_t read(int, void *, size_t);
ssize_t write(int, const void *, size_t);
i64 lseek(int, i64, int);
ssize_t pread(int, void *, size_t, i64);

struct addr4 {
    u8 len, family;
    u16 port;
    u32 ip;
    u8 zero[8];
};

struct addr6 {
    u8 len, family;
    u16 port;
    u32 flow;
    u8 ip[16];
    u32 scope;
};

struct addru {
    u8 len, family;
    char path[104];
};

int socket(int, int, int);
int socketpair(int, int, int, int *);
int bind(int, const void *, u32);
int listen(int, int);
int accept(int, void *, u32 *);
int connect(int, const void *, u32);
int getsockname(int, void *, u32 *);
int getpeername(int, void *, u32 *);
int getsockopt(int, int, int, void *, u32 *);
int setsockopt(int, int, int, const void *, u32);
int shutdown(int, int);
ssize_t send(int, const void *, size_t, int);
ssize_t recv(int, void *, size_t, int);
ssize_t sendto(int, const void *, size_t, int, const void *, u32);
ssize_t recvfrom(int, void *, size_t, int, void *, u32 *);

struct iov {
    void *p;
    size_t n;
};

struct msg {
    void *name;
    u32 namelen;
    struct iov *iov;
    int iovlen;
    void *ctl;
    u32 ctllen;
    int flags;
};

struct chead {
    u32 len;
    int level, type;
};

ssize_t sendmsg(int, const struct msg *, int);
ssize_t recvmsg(int, struct msg *, int);
int sendfile(int, int, i64, i64 *, void *, int);
int fclonefileat(int, int, const char *, u32);
int fcopyfile(int, int, void *, u32);
void *copyfile_state_alloc(void);
int copyfile_state_free(void *);
int copyfile_state_get(void *, u32, void *);

struct info {
    int flags, family, type, proto;
    u32 len;
    char *name;
    void *addr;
    struct info *next;
};

int getaddrinfo(const char *, const char *, const struct info *, struct info **);
void freeaddrinfo(struct info *);
const char *gai_strerror(int);
int getnameinfo(const void *, u32, char *, u32, char *, u32, int);

struct ifa {
    struct ifa *next;
    char *name;
    u32 flags;
    u8 *addr, *mask, *dst;
    void *data;
};

int getifaddrs(struct ifa **);
unsigned if_nametoindex(const char *);
char *strcpy(char *, const char *);
void freeifaddrs(struct ifa *);
const char *inet_ntop(int, const void *, char *, u32);
int inet_pton(int, const char *, void *);

struct pfd {
    int fd;
    short ev, got;
};

int poll(struct pfd *, u32, int);

struct tv {
    i64 s;
    int us;
};

int select(int, void *, void *, void *, struct tv *);

struct kev {
    size_t id;
    short filter;
    u16 flags;
    u32 fflags;
    long data;
    void *user;
};

struct kev64 {
    u64 id;
    short filter;
    u16 flags;
    u32 fflags;
    i64 data;
    u64 user, ext[2];
};

int kqueue(void);
int kevent(int, const struct kev *, int, struct kev *, int, const Time *);
int kevent64(int, const struct kev64 *, int, struct kev64 *, int, u32, const Time *);

struct sfs {
    u32 bsize;
    int iosize;
    u64 blocks, bfree, bavail, files, ffree;
    int fsid[2];
    u32 owner, type, flags, sub;
    char kind[16], on[1024], from[1024];
    u32 rest[8];
};

int statfs(const char *, struct sfs *) __asm__("_statfs$INODE64");
int fstatfs(int, struct sfs *) __asm__("_fstatfs$INODE64");

struct st {
    int dev;
    u16 mode, nlink;
    u64 ino;
    u32 uid, gid;
    int rdev;
    Time a, m, c, b;
    i64 size, blocks;
    int blksize;
    u32 flags, gen;
    int spare;
    i64 q[2];
};

int fstat(int, struct st *) __asm__("_fstat$INODE64");
int stat(const char *, struct st *) __asm__("_stat$INODE64");

struct dirent {
    u64 ino, off;
    u16 len, namelen;
    u8 type;
    char name[1024];
};

int scandir(const char *, struct dirent ***, int (*)(const struct dirent *),
            int (*)(const struct dirent **, const struct dirent **)) __asm__("_scandir$INODE64");
int alphasort(const struct dirent **, const struct dirent **) __asm__("_alphasort$INODE64");
int setxattr(const char *, const char *, const void *, size_t, u32, int);
ssize_t getxattr(const char *, const char *, void *, size_t, u32, int);
ssize_t listxattr(const char *, char *, size_t, int);
int removexattr(const char *, const char *, int);
int getrlimit(int, u64 *);
int setrlimit(int, const u64 *);

struct termios {
    unsigned long i, o, c, l;
    u8 cc[20];
    unsigned long in, out;
};

int tcgetattr(int, struct termios *);
int tcsetattr(int, int, const struct termios *);
int posix_openpt(int);
int grantpt(int);
int unlockpt(int);
void cfmakeraw(struct termios *);
unsigned long cfgetospeed(const struct termios *);

struct pw {
    char *name, *pass;
    u32 uid, gid;
    i64 change;
    char *class, *gecos, *dir, *shell;
    i64 expire;
};

struct pw *getpwuid(u32);
u32 getuid(void);
int *sem_open(const char *, int, ...);
int sem_close(int *);
int sem_unlink(const char *);
int sem_wait(int *);
int sem_trywait(int *);
int sem_post(int *);
int posix_spawn(int *, const char *, void **, void **, char *const *, char *const *);
int posix_spawnp(int *, const char *, void **, void **, char *const *, char *const *);
int posix_spawn_file_actions_init(void **);
int posix_spawn_file_actions_destroy(void **);
int posix_spawn_file_actions_adddup2(void **, int, int);
int posix_spawn_file_actions_addclose(void **, int);
int posix_spawn_file_actions_addopen(void **, int, const char *, int, u16);
int posix_spawnattr_init(void **);
int posix_spawnattr_destroy(void **);
int posix_spawnattr_setflags(void **, short);

extern char **environ;

struct sinfo {
    int signo, err, code, pid;
    u32 uid;
    int status;
    void *addr, *value;
    long band, pad[7];
};

struct sact {
    void (*f)(int, struct sinfo *, void *);
    u32 mask;
    int flags;
};

int sigaction(int, const struct sact *, struct sact *);
int sigprocmask(int, const u32 *, u32 *);
int pthread_sigmask(int, const u32 *, u32 *);
int pthread_kill(Thread, int);
int sigaltstack(const void *, void *);
int raise(int);
Thread pthread_self(void);
void (*signal(int, void (*)(int)))(int);
int flock(int, int);
int madvise(void *, size_t, int);
void *mmap(void *, size_t, int, int, int, i64);
int munmap(void *, size_t);
int mprotect(void *, size_t, int);
size_t strlcpy(char *, const char *, size_t);
char *strerror(int);
extern int _NSGetExecutablePath(char *, u32 *);

static u16 swap16(u16 v) {
    return v >> 8 | v << 8;
}

static char dir[256], self[1024];

static void files(void) {
    char p[300], q[300];
    snprintf(p, 300, "%s/a", dir);
    snprintf(q, 300, "%s/b", dir);
    int f = open(p, 0x0002 | 0x0200 | 0x0800, 0644);
    OK(f >= 0);
    OK(open(p, 0x0002 | 0x0200 | 0x0800, 0644) == -1 && errno == 17);
    OK(write(f, "hello world", 11) == 11);
    struct st s;
    OK(fstat(f, &s) == 0 && s.size == 11 && (s.mode & 0170777) == 0100644 && s.uid == getuid());
    OK(fcntl(f, 3) == 2);
    OK(fcntl(f, 4, 4) == 0 && (fcntl(f, 3) & 4));
    OK(fcntl(f, 51) == 0 || errno == 25 || errno == 45);
    char path[1024] = "";
    OK(fcntl(f, 50, path) == 0 && strstr(path, "/a"));

    struct {
        i64 start, len;
        int pid;
        short type, whence;
    } lk = {0, 0, 0, 3, 0};

    OK(fcntl(f, 8, &lk) == 0);
    lk.type = 2;
    OK(fcntl(f, 8, &lk) == 0);
    OK(flock(f, 2) == 0 && flock(f, 8) == 0);
    struct sfs sf;
    memset(&sf, 0xff, sizeof sf);
    OK(sizeof sf == 2168);
    OK(statfs(dir, &sf) == 0 && sf.bsize >= 512 && sf.blocks > 0 && sf.bavail <= sf.blocks &&
       sf.on[0] == '/' && strlen(sf.kind) > 0);
    struct sfs sg;
    OK(fstatfs(f, &sg) == 0 && sg.blocks == sf.blocks);
    int r = setxattr(p, "user.test", "value", 5, 0, 0);
    if (r == 0) {
        char v[16];
        OK(getxattr(p, "user.test", v, 16, 0, 0) == 5 && !memcmp(v, "value", 5));
        char l[256];
        ssize_t n = listxattr(p, l, 256, 0);
        OK(n > 0);
        OK(removexattr(p, "user.test", 0) == 0);
        OK(getxattr(p, "user.test", v, 16, 0, 0) == -1 && errno == 93);
    } else
        printf("no extended attributes here: errno %d\n", errno);
    close(open(q, 0x0201, 0600));
    struct dirent **l;
    int n = scandir(dir, &l, 0, alphasort);
    OK(n == 4);
    if (n == 4) {
        OK(!strcmp(l[2]->name, "a") && l[2]->namelen == 1 && l[2]->type == 8 &&
           !strcmp(l[3]->name, "b"));
        for (int i = 0; i < n; i++)
            free(l[i]);
        free(l);
    }

    OK(ftruncate(f, 1 << 20) == 0);
    u8 *m = mmap(0, 1 << 20, 3, 1, f, 0);
    OK(m != (void *)-1 && !memcmp(m, "hello", 5));
    munmap(m, 1 << 20);
    m = mmap(0, 1 << 16, 3, 0x1002, -1, 0);
    OK(m != (void *)-1);
    m[5] = 9;
    OK(madvise(m, 1 << 16, 7) == 0);
    OK(madvise(m, 1 << 16, 8) == 0);
    OK(mprotect(m, 4096, 1) == 0);
    munmap(m, 1 << 16);
    close(f);
    unlink(p);
    unlink(q);
    OK(!strcmp(strerror(35), "Resource temporarily unavailable"));
    OK(open("/nowhere/at/all", 0) == -1 && errno == 2);
    OK(close(999) == -1 && errno == 9);
    u64 rl[2];
    OK(getrlimit(8, rl) == 0 && rl[0] > 0 && rl[0] <= rl[1]);
    u64 want[2] = {rl[0] - 1, rl[1]}, now[2];
    OK(setrlimit(8, want) == 0 && getrlimit(8, now) == 0 && now[0] == rl[0] - 1);
    setrlimit(8, rl);
    struct pw *u = getpwuid(getuid());
    OK(u && u->uid == getuid() && u->dir[0] == '/' && u->shell[0] == '/');
    int t = posix_openpt(2);
    OK(t >= 0);
    if (t >= 0) {
        struct termios a, b;
        OK(tcgetattr(t, &a) == 0 && (a.l & 0x100) && (a.l & 8) && a.cc[16] == 1);
        b = a;
        cfmakeraw(&b);
        OK(!(b.l & 0x108));
        OK(tcsetattr(t, 0, &b) == 0 && tcgetattr(t, &a) == 0 && !(a.l & 0x108));
        OK(cfgetospeed(&a) == 38400);

        struct {
            u16 row, col, x, y;
        } w = {40, 100, 0, 0}, w2;

        OK(ioctl(t, 0x80087467, &w) == 0 && ioctl(t, 0x40087468, &w2) == 0 && w2.row == 40 &&
           w2.col == 100);
        close(t);
    }

    snprintf(p, 60, "/fbx%d", getpid());
    int *sm = sem_open(p, 0x200, 0600, 1);
    OK(sm != (int *)-1);
    OK(sem_wait(sm) == 0 && sem_trywait(sm) == -1 && errno == 35);
    OK(sem_post(sm) == 0 && sem_trywait(sm) == 0);
    sem_close(sm);
    OK(sem_unlink(p) == 0);
}

static void sockets(void) {
    int one = 1, v = 0;
    u32 n = 4;
    int l = socket(2, 1, 0);
    OK(l >= 0);
    OK(setsockopt(l, 0xffff, 4, &one, 4) == 0);
    OK(setsockopt(l, 0xffff, 0x1022, &one, 4) == 0);
    struct addr4 a = {16, 2, 0, 0x0100007f};
    OK(bind(l, &a, 16) == 0 && listen(l, 5) == 0);
    struct addr4 b = {0};
    n = 16;
    OK(getsockname(l, &b, &n) == 0 && n == 16 && b.len == 16 && b.family == 2 && b.ip == a.ip &&
       b.port);
    n = 4;
    OK(getsockopt(l, 0xffff, 0x1008, &v, &n) == 0 && v == 1);
    n = 4;
    OK(getsockopt(l, 0xffff, 2, &v, &n) == 0 && v);
    OK(fcntl(l, 4, 4) == 0);
    struct addr4 who;
    n = 16;
    OK(accept(l, &who, &n) == -1 && errno == 35);
    int c = socket(2, 1, 6);
    OK(fcntl(c, 4, 4) == 0);
    int r = connect(c, &b, 16);
    OK(r == 0 || errno == 36);
    struct pfd p[2] = {{l, 1, 0}, {c, 4, 0}};
    OK(poll(p, 2, 2000) >= 1);
    usleep(2000);
    n = 16;
    int s = accept(l, &who, &n);
    OK(s >= 0 && n == 16 && who.family == 2 && who.len == 16);
    OK(fcntl(s, 3) & 4);
    n = 4;
    OK(getsockopt(c, 0xffff, 0x1007, &v, &n) == 0 && v == 0);
    OK(setsockopt(c, 6, 1, &one, 4) == 0);
    n = 4;
    OK(getsockopt(c, 6, 1, &v, &n) == 0 && v);
    int keep = 77;
    OK(setsockopt(c, 6, 0x10, &keep, 4) == 0);
    n = 4;
    OK(getsockopt(c, 6, 0x10, &v, &n) == 0 && v == 77);
    struct tv t = {3, 500000}, t2 = {0};
    OK(setsockopt(c, 0xffff, 0x1006, &t, 16) == 0);
    n = 16;
    OK(getsockopt(c, 0xffff, 0x1006, &t2, &n) == 0 && t2.s == 3 && t2.us == 500000);
    int big = 100000;
    OK(setsockopt(c, 0xffff, 0x1001, &big, 4) == 0);
    n = 4;
    OK(getsockopt(c, 0xffff, 0x1001, &v, &n) == 0 && v == 100000);
    OK(send(c, "abcdef", 6, 0x80000) == 6);
    usleep(1000);
    char x[64];
    OK(recv(s, x, 3, 2) == 3 && !memcmp(x, "abc", 3));
    n = 4;
    OK(getsockopt(s, 0xffff, 0x1020, &v, &n) == 0 && v == 6);
    OK(ioctl(s, 0x4004667f, &v) == 0 && v == 6);
    OK(recv(s, x, 64, 0x80) == 6);
    OK(recv(s, x, 64, 0) == -1 && errno == 35);
    OK(recv(c, x, 64, 0x80) == -1 && errno == 35);
    u32 set[32] = {0};
    set[c / 32] |= 1u << c % 32;
    struct tv z = {0, 5000};
    OK(select(c + 1, set, 0, 0, &z) == 0 && z.us == 5000 && !set[c / 32]);
    set[c / 32] |= 1u << c % 32;
    OK(select(c + 1, 0, set, 0, &z) == 1 && set[c / 32] >> c % 32 & 1);
    char fn[300];
    snprintf(fn, 300, "%s/s", dir);
    int f = open(fn, 0x202, 0600);
    write(f, "0123456789", 10);
    i64 len = 4;
    OK(sendfile(f, c, 3, &len, 0, 0) == 0 && len == 4);
    len = 0;
    OK(sendfile(f, c, 8, &len, 0, 0) == 0 && len == 2);
    usleep(1000);
    OK(recv(s, x, 64, 0) == 6 && !memcmp(x, "345689", 6));
    char copy[310];
    snprintf(copy, 310, "%s.copy", fn);
    OK(fclonefileat(f, -2, copy, 0) == -1 && errno == 45);
    int g = open(copy, 0x202, 0644);
    void *state = copyfile_state_alloc();
    i64 copied = 0;
    lseek(f, 0, 0);
    OK(fcopyfile(f, g, state, 0xf) == 0);
    OK(copyfile_state_get(state, 8, &copied) == 0 && copied == 10);
    copyfile_state_free(state);
    OK(pread(g, x, 64, 0) == 10 && !memcmp(x, "0123456789", 10));
    close(g);
    unlink(copy);
    close(f);
    unlink(fn);
    close(s);
    usleep(1000);
    OK(recv(c, x, 64, 0) == 0);
    send(c, "x", 1, 0);
    usleep(1000);
    OK(send(c, "x", 1, 0) == -1 && errno == 32);
    close(c);
    close(l);
    int u6 = socket(30, 2, 0);
    struct addr6 a6 = {28, 30, 0, 0, {0}, 0};
    a6.ip[15] = 1;
    if (u6 >= 0 && bind(u6, &a6, 28) == 0) {
        n = 28;
        OK(getsockname(u6, &a6, &n) == 0 && a6.family == 30 && a6.len == 28);
        OK(setsockopt(u6, 41, 61, &one, 4) == 0);
        OK(sendto(u6, "six", 3, 0, &a6, 28) == 3);
        struct addr6 g;
        u8 ctl[64];
        struct iov io = {x, 64};
        struct msg m = {&g, 28, &io, 1, ctl, 64, 0};
        OK(recvmsg(u6, &m, 0) == 3 && m.namelen == 28 && g.family == 30);
        struct chead *h = (void *)ctl;
        OK(m.ctllen == 32 && h->len == 32 && h->level == 41 && h->type == 46 &&
           ((u8 *)(h + 1))[15] == 1);
    }

    close(u6);
    {
        int g = socket(2, 2, 17), t = socket(2, 1, 6);
        v = 0;
        n = 4;
        OK(getsockopt(g, 0, 3, &v, &n) == 0 && v == 0x80);
        v = 1;
        n = 4;
        OK(getsockopt(t, 0, 3, &v, &n) == 0 && v == 0);
        close(g);
        close(t);
        if ((g = socket(30, 2, 0)) >= 0) {
            v = 0;
            n = 4;
            OK(getsockopt(g, 41, 36, &v, &n) == 0 && v == 0x80);
            close(g);
        }
    }

    int u = socket(2, 2, 17);
    a.port = 0;
    bind(u, &a, 16);
    n = 16;
    getsockname(u, &b, &n);
    OK(setsockopt(u, 0, 7, &one, 4) == 0);
    OK(sendto(u, "udp", 3, 0, &b, 16) == 3);
    {
        u8 ctl[64];
        struct iov io = {x, 2};
        struct msg m = {&who, 16, &io, 1, ctl, 64, 0};
        OK(recvmsg(u, &m, 0) == 2 && (m.flags & 0x10));
        struct chead *h = (void *)ctl;
        OK(m.ctllen == 16 && h->level == 0 && h->type == 7 && *(u32 *)(h + 1) == a.ip);
    }

    int ttl = 9;
    OK(setsockopt(u, 0, 4, &ttl, 4) == 0);
    n = 4;
    OK(getsockopt(u, 0, 4, &v, &n) == 0 && v == 9);
    OK(setsockopt(u, 0, 28, &one, 4) == 0);
    n = 4;
    OK(getsockopt(u, 0, 28, &v, &n) == 0 && v == 1);
    OK(setsockopt(u, 6, 0x999, &one, 4) == -1 && errno == 42);
    a.port = swap16(1);
    connect(u, &a, 16);
    send(u, "x", 1, 0);
    usleep(1000);
    OK(send(u, "x", 1, 0) == -1 && errno == 61);
    close(u);

    int sp[2];
    OK(socketpair(1, 1, 0, sp) == 0);
    int pp[2];
    pipe(pp);
    {
        u8 ctl[16];
        struct chead *h = (void *)ctl;
        h->len = 16;
        h->level = 0xffff;
        h->type = 1;
        *(int *)(h + 1) = pp[1];
        struct iov io = {"F", 1};
        struct msg m = {0, 0, &io, 1, ctl, 16, 0};
        OK(sendmsg(sp[0], &m, 0) == 1);
        u8 c2[64];
        struct iov i2 = {x, 8};
        struct msg m2 = {0, 0, &i2, 1, c2, 64, 0};
        OK(recvmsg(sp[1], &m2, 0) == 1 && m2.ctllen == 16);
        h = (void *)c2;
        OK(h->len == 16 && h->level == 0xffff && h->type == 1);
        int g = *(int *)(h + 1);
        OK(g != pp[1] && write(g, "way", 3) == 3 && read(pp[0], x, 9) == 3);
        close(g);
    }

    close(pp[0]);
    close(pp[1]);
    close(sp[0]);
    close(sp[1]);
    {
        int in = socket(2, 2, 0), out = socket(2, 2, 0), got = 0;
        static u8 pk[1200];
        struct addr4 t = {16, 2, 0, 0x0100007f};
        u32 tn = 16;
        bind(in, &t, 16);
        getsockname(in, &t, &tn);
        for (int i = 0; i < 600; i++)
            sendto(out, pk, 1200, 0, &t, 16);
        while (recv(in, pk, 1200, 0x80) > 0)
            got++;
        OK(got > 150);
        close(in);
        close(out);
    }

    struct addru ua = {0, 1};
    snprintf(ua.path, 104, "%s/sock", dir);
    int us = socket(1, 1, 0);
    OK(bind(us, &ua, sizeof ua) == 0);
    listen(us, 1);
    int uc = socket(1, 1, 0);
    OK(connect(uc, &ua, sizeof ua) == 0);
    struct addru ub;
    n = sizeof ub;
    OK(getpeername(uc, &ub, &n) == 0 && ub.family == 1 && !strcmp(ub.path, ua.path));
    close(us);
    close(uc);
    unlink(ua.path);

    struct info h = {0x1000 | 4, 0, 1}, *res = 0;
    OK(getaddrinfo("127.0.0.1", "80", &h, &res) == 0 && res);
    if (res) {
        struct addr4 *q = res->addr;
        OK(res->family == 2 && res->len == 16 && q->len == 16 && q->family == 2 &&
           q->port == swap16(80) && q->ip == a.ip);
        freeaddrinfo(res);
    }

    OK(getaddrinfo("::1", "443", &h, &res) == 0 && res->family == 30 &&
       ((struct addr6 *)res->addr)->ip[15] == 1);
    char host[64], serv[16];
    OK(getnameinfo(res->addr, res->len, host, 64, serv, 16, 2 | 8) == 0 && !strcmp(host, "::1") &&
       !strcmp(serv, "443"));
    freeaddrinfo(res);
    OK(getaddrinfo("not a number", 0, &h, &res) == 8);
    OK(strlen(gai_strerror(8)) > 5);
    h.flags = 2;
    if (getaddrinfo("localhost", 0, &h, &res) == 0) {
        OK(res->name && strlen(res->name) > 0);
        freeaddrinfo(res);
    }
    char t6[64];
    u8 raw[16];
    OK(inet_pton(30, "fe80::1", raw) == 1 && !strcmp(inet_ntop(30, raw, t6, 64), "fe80::1"));
    OK(inet_ntop(10, raw, t6, 64) == 0 && errno == 47);
    struct ifa *il, *i;
    int lo = 0, link = 0, named = 0;
    OK(getifaddrs(&il) == 0);
    for (i = il; i; i = i->next) {
        if (i->addr && i->addr[1] == 2 && *(u32 *)(i->addr + 4) == a.ip)
            lo = i->flags & 8 && i->flags & 1 && i->mask && i->mask[1] == 2;
        if (i->addr && i->addr[1] == 18) {
            link++;
            if (i->addr[0] >= 20 && i->addr[5] == strlen(i->name) &&
                !strncmp((char *)i->addr + 8, i->name, i->addr[5]) && i->data)
                named++;
        }
    }

    OK(lo && link && link == named);
    freeifaddrs(il);

    {
        u8 q[288] = "";
        strcpy((char *)q, if_nametoindex("lo0") ? "lo0" : "lo");
        q[16] = 28;
        q[17] = 30;
        q[39] = 1;
        int s6 = socket(30, 2, 0);
        if (s6 >= 0) {
            OK(ioctl(s6, 0xc1206949, q) == 0 && *(int *)(q + 16) == 0);
            memset(q + 16, 0, 28);
            q[24] = 0x20;
            OK(ioctl(s6, 0xc1206949, q) == -1 && errno == 49);
            close(s6);
        }
    }
}

static int kq1(int q, struct kev *e, int ms) {
    Time t = {ms / 1000, ms % 1000 * 1000000ll};
    return kevent(q, 0, 0, e, 1, &t);
}

static void *poke(void *p) {
    usleep(20000);
    struct kev k = {5, -10, 0, 0x01000000, 0, 0};
    kevent((int)(long)p, &k, 1, 0, 0, 0);
    return 0;
}

static void queues(void) {
    int q = kqueue();
    OK(q >= 0);
    struct kev e, k = {0};
    Time none = {0, 0};
    OK(kevent(q, 0, 0, &e, 1, &none) == 0);
    int p[2];
    pipe(p);
    k = (struct kev){p[0], -1, 1, 0, 0, (void *)7};
    OK(kevent(q, &k, 1, 0, 0, 0) == 0);
    OK(kq1(q, &e, 0) == 0);
    write(p[1], "abc", 3);
    OK(kq1(q, &e, 100) == 1 && e.id == p[0] && e.filter == -1 && e.data == 3 &&
       e.user == (void *)7 && !(e.flags & 0x8000));
    OK(kq1(q, &e, 0) == 1);
    char x[8];
    read(p[0], x, 8);
    OK(kq1(q, &e, 0) == 0);
    k.flags = 1 | 0x20;
    kevent(q, &k, 1, 0, 0, 0);
    write(p[1], "a", 1);
    OK(kq1(q, &e, 100) == 1);
    OK(kq1(q, &e, 0) == 0);
    write(p[1], "b", 1);
    OK(kq1(q, &e, 100) == 1 && e.data == 2);
    read(p[0], x, 8);
    k.flags = 1 | 0x10;
    kevent(q, &k, 1, 0, 0, 0);
    write(p[1], "c", 1);
    OK(kq1(q, &e, 100) == 1);
    OK(kq1(q, &e, 0) == 0);
    k.flags = 2;
    OK(kevent(q, &k, 1, 0, 0, 0) == -1 && errno == 2);
    read(p[0], x, 8);
    k = (struct kev){p[0], -1, 1 | 0x80, 0, 0, 0};
    kevent(q, &k, 1, 0, 0, 0);
    close(p[1]);
    OK(kq1(q, &e, 100) == 1 && (e.flags & 0x8000) && e.data == 0);
    OK(kq1(q, &e, 0) == 0);
    k.flags = 4;
    OK(kevent(q, &k, 1, 0, 0, 0) == 0);
    OK(kq1(q, &e, 100) == 1);
    close(p[0]);
    OK(kq1(q, &e, 0) == 0);
    int s[2];
    socketpair(1, 1, 0, s);
    struct kev two[2] = {{s[0], -1, 1 | 0x40}, {s[0], -2, 1 | 0x40}}, r[4];
    OK(kevent(q, two, 2, r, 4, 0) == 2 && (r[0].flags & 0x4000) && r[0].data == 0);
    write(s[1], "hi", 2);
    OK(kevent(q, 0, 0, r, 4, 0) == 2 && r[0].filter + r[1].filter == -3);
    two[1].flags = 2;
    kevent(q, two + 1, 1, 0, 0, 0);
    OK(kevent(q, 0, 0, r, 4, 0) == 1 && r[0].filter == -1 && r[0].data == 2);
    two[0].flags = 2;
    kevent(q, two, 1, 0, 0, 0);
    close(s[0]);
    close(s[1]);
    u64 t0 = mach_absolute_time();
    k = (struct kev){1, -7, 1, 0, 20, 0};
    kevent(q, &k, 1, 0, 0, 0);
    OK(kq1(q, &e, 1000) == 1 && e.filter == -7 && e.id == 1 && e.data == 1);
    u64 d = mach_absolute_time() - t0;
    OK(d >= 19 * MS && d < 60 * MS);
    usleep(50000);
    OK(kq1(q, &e, 0) == 1 && e.data >= 2);
    k.flags = 2;
    kevent(q, &k, 1, 0, 0, 0);
    k = (struct kev){2, -7, 1 | 0x10, 2, 3000, 0};
    t0 = mach_absolute_time();
    kevent(q, &k, 1, 0, 0, 0);
    OK(kq1(q, &e, 1000) == 1);
    d = mach_absolute_time() - t0;
    OK(d >= 3 * MS && d < 40 * MS);
    OK(kq1(q, &e, 10) == 0);
    k = (struct kev){5, -10, 1 | 0x20, 0, 0, (void *)9};
    kevent(q, &k, 1, 0, 0, 0);
    OK(kq1(q, &e, 0) == 0);
    Thread t;
    pthread_create(&t, 0, poke, (void *)(long)q);
    OK(kevent(q, 0, 0, &e, 1, 0) == 1 && e.filter == -10 && e.id == 5 && e.user == (void *)9);
    OK(kq1(q, &e, 0) == 0);
    pthread_join(t, 0);
    k = (struct kev){5, -10, 0, 0xc0000000 | 0x01000000 | 0x1234};
    kevent(q, &k, 1, 0, 0, 0);
    OK(kq1(q, &e, 100) == 1 && (e.fflags & 0xffffff) == 0x1234);
    signal(30, (void (*)(int))1);
    k = (struct kev){30, -6, 1};
    OK(kevent(q, &k, 1, 0, 0, 0) == 0);
    kill(getpid(), 30);
    OK(kq1(q, &e, 500) == 1 && e.filter == -6 && e.id == 30 && e.data >= 1);
    k.flags = 2;
    kevent(q, &k, 1, 0, 0, 0);
    signal(30, 0);
    int c = fork();
    if (!c) {
        usleep(20000);
        _exit(7);
    }
    k = (struct kev){c, -5, 1, 0x80000000 | 0x04000000};
    OK(kevent(q, &k, 1, 0, 0, 0) == 0);
    OK(kq1(q, &e, 2000) == 1 && e.filter == -5 && e.id == c && (e.fflags & 0x80000000) &&
       e.data == 7 << 8);
    int st;
    OK(waitpid(c, &st, 0) == c && st == 7 << 8);
    k.id = c;
    OK(kevent(q, &k, 1, 0, 0, 0) == -1 && errno == 3);
    char fn[300];
    snprintf(fn, 300, "%s/v", dir);
    int f = open(fn, 0x202, 0600);
    k = (struct kev){f, -4, 1 | 0x20, 1 | 2};
    OK(kevent(q, &k, 1, 0, 0, 0) == 0);
    OK(kq1(q, &e, 0) == 0);
    write(f, "x", 1);
    OK(kq1(q, &e, 500) == 1 && e.filter == -4 && (e.fflags & 2));
    lseek(f, 0, 0);
    k = (struct kev){f, -1, 1};
    OK(kevent(q, &k, 1, 0, 0, 0) == 0);
    OK(kq1(q, &e, 100) == 1 && e.data == 1);
    k.flags = 2;
    kevent(q, &k, 1, 0, 0, 0);
    close(f);
    unlink(fn);

    f = open("/etc/passwd", 0);
    k = (struct kev){f, -1, 1};
    kevent(q, &k, 1, 0, 0, 0);
    OK(kq1(q, &e, 100) == 1);
    close(f);
    OK(kq1(q, &e, 0) == 0);
    pipe(p);
    k.id = p[0];
    OK(p[0] == f && kevent(q, &k, 1, 0, 0, 0) == 0);
    OK(kq1(q, &e, 0) == 0);
    write(p[1], "z", 1);
    OK(kq1(q, &e, 100) == 1);
    close(p[0]);
    close(p[1]);
    struct kev64 a = {77, -10, 1, 0, 0, 5, {1, 2}}, b;
    kevent64(q, &a, 1, 0, 0, 0, 0);
    a.flags = 0;
    a.fflags = 0x01000000;
    kevent64(q, &a, 1, 0, 0, 0, 0);
    OK(kevent64(q, 0, 0, &b, 1, 0, 0) == 1 && b.id == 77);
    OK(sizeof a == 48 && sizeof k == 32);
    close(q);
    OK(kq1(q, &e, 0) == -1 && errno == 9);
}

static _Atomic int seen, info_ok;
static u8 *page;

static void on(int s, struct sinfo *i, void *c) {
    seen += s;
    info_ok = i && i->signo == s;
}

static void fault(int s, struct sinfo *i, void *c) {
    seen = s;
    info_ok = i->addr == page + 100;
    u64 *st = (u64 *)*(void **)((char *)c + 48);
    info_ok = info_ok && c && st;
    mprotect(page, 4096, 3);
}

static void *sleeper(void *p) {
    usleep(300000);
    return 0;
}

static void signals(void) {
    struct sact a = {on, 0, 0x40}, old;
    OK(sigaction(30, &a, &old) == 0 && old.f == 0);
    OK(raise(30) == 0 && seen == 30 && info_ok);
    u32 m = 1u << 29, before;
    OK(sigprocmask(1, &m, &before) == 0);
    seen = 0;
    kill(getpid(), 30);
    OK(seen == 0);
    u32 cur;
    sigprocmask(0, 0, &cur);
    OK(cur == (before | m));
    sigprocmask(3, &before, 0);
    OK(seen == 30);
    a.flags = 4;
    sigaction(30, &a, 0);
    OK(sigaction(30, 0, &old) == 0 && (old.flags & 4) == 4);
    raise(30);
    OK(sigaction(30, 0, &old) == 0 && old.f == 0);
    page = mmap(0, 4096, 0, 0x1002, -1, 0);
    struct sact f = {fault, 0, 0x40};
    sigaction(10, &f, 0);
    sigaction(11, &f, 0);
    seen = 0;
    page[100] = 3;
    OK(page[100] == 3 && (seen == 10 || seen == 11) && info_ok);
    a.f = 0;
    a.flags = 0;
    sigaction(10, &a, 0);
    sigaction(11, &a, 0);
    int st, c = fork();
    if (!c) {
        kill(getpid(), 30);
        _exit(1);
    }
    waitpid(c, &st, 0);
    OK((st & 127) == 30);
    c = fork();
    if (!c) {
        usleep(200000);
        _exit(0);
    }
    OK(waitpid(c, &st, 1) == 0);
    kill(c, 17);
    OK(waitpid(c, &st, 2) == c && (st & 255) == 127 && st >> 8 == 17);
    kill(c, 19);
    kill(c, 9);
    OK(waitpid(c, &st, 0) == c && st == 9);
    OK(waitpid(c, &st, 0) == -1 && errno == 10);
}

int atexit(void (*)(void));
int dup2(int, int);
int fflush(void *);
void exit(int) __attribute__((noreturn));

static void first(void) {
    write(1, "1", 1);
}

static void second(void) {
    write(1, "2", 1);
}

static void spawns(void) {
    int p[2], pid, st;
    pipe(p);
    void *fa, *at;
    posix_spawn_file_actions_init(&fa);
    posix_spawn_file_actions_adddup2(&fa, p[1], 1);
    posix_spawn_file_actions_addclose(&fa, p[0]);
    posix_spawnattr_init(&at);
    posix_spawnattr_setflags(&at, 0x4000);
    char *v[] = {"sh", "-c", "echo out $FBX; ls /proc/self/fd | wc -l", 0};
    setenv("FBX", "env", 1);
    OK(posix_spawn(&pid, "/bin/sh", &fa, &at, v, environ) == 0);
    close(p[1]);
    char x[256] = {0};
    int n = 0, r;
    while ((r = read(p[0], x + n, 255 - n)) > 0)
        n += r;
    OK(waitpid(pid, &st, 0) == pid && st == 0);
    OK(!strncmp(x, "out env\n", 8));
    OK(atoi(x + 8) <= 4);
    close(p[0]);
    posix_spawn_file_actions_destroy(&fa);
    posix_spawnattr_destroy(&at);
    OK(posix_spawn(&pid, "/no/such/file", 0, 0, v, environ) == 2);
    char *w[] = {"posix", "child", "two words", 0};
    OK(posix_spawn(&pid, self, 0, 0, w, environ) == 0);
    OK(waitpid(pid, &st, 0) == pid && st == 42 << 8);

    fflush(0);
    pipe(p);
    if (!(pid = fork())) {
        dup2(p[1], 1);
        atexit(first);
        atexit(second);
        printf("rest");
        exit(3);
    }

    close(p[1]);
    n = 0;
    while ((r = read(p[0], x + n, 255 - n)) > 0)
        n += r;
    x[n] = 0;
    close(p[0]);
    OK(waitpid(pid, &st, 0) == pid && st == 3 << 8);
    OK(!strcmp(x, "21rest"));
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "child"))
        return argc == 3 && !strcmp(argv[2], "two words") && !strcmp(getenv("FBX"), "env") ? 42 : 1;
    u32 n = 1024;
    _NSGetExecutablePath(self, &n);
    const char *t = getenv("TMPDIR");
    snprintf(dir, 256, "%s/fbx%d", t ? t : "/tmp", getpid());
    OK(mkdir(dir, 0700) == 0);
    printf("files\n");
    files();
    printf("sockets\n");
    sockets();
    printf("queues\n");
    queues();
    printf("signals\n");
    signals();
    printf("spawns\n");
    spawns();
    OK(rmdir(dir) == 0);
    printf(bad ? "%d bad\n" : "posix ok\n", bad);
    return bad != 0;
}
