#include "posix.h"

#ifdef __aarch64__
#define PROCESSOR "arm64"
#else
#define PROCESSOR "x86_64"
#endif

extern u32 mach_task_self_;
extern u32 bootstrap_port;
extern u32 vm_page_size;
extern size_t vm_page_mask;
extern u64 NDR_record;

u32 mach_host_self(void);
u32 mach_thread_self(void);
u32 mig_get_reply_port(void);
int getpid(void);
int kqueue(void);
int close(int);
int sysctlbyname(const char *, void *, size_t *, void *, size_t);
int sysctl(int *, u32, void *, size_t *, void *, size_t);
int sysctlnametomib(const char *, int *, size_t *);
long sysconf(int);
int host_info(u32, int, void *, u32 *);
int host_statistics(u32, int, void *, u32 *);
int host_statistics64(u32, int, void *, u32 *);
int host_processor_info(u32, int, u32 *, u32 **, u32 *);
int host_page_size(u32, size_t *);
int host_get_clock_service(u32, int, u32 *);
int clock_get_time(u32, u32 *);
int mach_timebase_info(u32 *);
int mach_wait_until(u64);
int task_info(u32, u32, void *, u32 *);
int thread_info(u32, u32, void *, u32 *);
int thread_get_state(u32, int, void *, u32 *);
int task_threads(u32, u32 **, u32 *);
int thread_policy_set(u32, u32, void *, u32);
int mach_port_allocate(u32, u32, u32 *);
int mach_port_insert_right(u32, u32, u32, u32);
int mach_port_deallocate(u32, u32);
int mach_port_mod_refs(u32, u32, u32, int);
int mach_port_destroy(u32, u32);
int mach_port_type(u32, u32, u32 *);
int mach_port_move_member(u32, u32, u32);
int mach_port_request_notification(u32, u32, int, u32, u32, u32, u32 *);
int mach_msg(void *, u32, u32, u32, u32, u32, u32);
int bootstrap_look_up(u32, const char *, u32 *);
int bootstrap_check_in(u32, const char *, u32 *);
int task_get_exception_ports(u32, u32, u32 *, u32 *, u32 *, int *, int *);
int task_set_exception_ports(u32, u32, u32, int, int);
const char *mach_error_string(int);
int semaphore_create(u32, u32 *, int, int);
int semaphore_destroy(u32, u32);
int semaphore_signal(u32);
int semaphore_signal_all(u32);
int semaphore_wait(u32);

struct mts {
    u32 s;
    int ns;
};

int semaphore_timedwait(u32, struct mts);
int __ulock_wait(u32, void *, u64, u32);
int __ulock_wake(u32, void *, u64);
int vm_allocate(u32, size_t *, size_t, int);
int vm_deallocate(u32, size_t, size_t);
int vm_protect(u32, size_t, size_t, int, int);
int mach_vm_region_recurse(u32, u64 *, u64 *, u32 *, void *, u32 *);
int vm_read_overwrite(u32, size_t, size_t, size_t, size_t *);
int mach_vm_read(u32, u64, u64, size_t *, u32 *);
int proc_pidinfo(int, int, u64, void *, int);
int proc_pidpath(int, void *, u32);
int proc_listallpids(int *, int);
int gethostuuid(u8 *, const Time *);
int uname(void *);
int getrusage(int, void *);
u32 getuid(void);
int pthread_mach_thread_np(Thread);
Thread pthread_self(void);
Thread pthread_from_mach_thread_np(u32);
int pthread_threadid_np(Thread, u64 *);
int pthread_setname_np(const char *);
int pthread_getname_np(Thread, char *, size_t);
void *pthread_get_stackaddr_np(Thread);
size_t pthread_get_stacksize_np(Thread);

struct kev64 {
    u64 id;
    short filter;
    u16 flags;
    u32 fflags;
    i64 data;
    u64 user, ext[2];
};

int kevent64(int, const struct kev64 *, int, struct kev64 *, int, u32, const Time *);
int pthread_mutex_init(Mutex *, void *);
int pthread_mutex_lock(Mutex *);
int pthread_mutex_trylock(Mutex *);
int pthread_mutex_unlock(Mutex *);
int pthread_mutex_destroy(Mutex *);
int pthread_mutexattr_init(void *);
int pthread_mutexattr_settype(void *, int);
int pthread_cond_wait(void *, Mutex *);
int pthread_cond_signal(void *);
int pthread_cond_broadcast(void *);
int pthread_cond_timedwait_relative_np(void *, Mutex *, const Time *);
int pthread_rwlock_rdlock(void *);
int pthread_rwlock_wrlock(void *);
int pthread_rwlock_trywrlock(void *);
int pthread_rwlock_unlock(void *);
int pthread_once(void *, void (*)(void));
int pthread_key_create(unsigned long *, void (*)(void *));
int pthread_setspecific(unsigned long, const void *);
int pthread_detach(Thread);
void os_unfair_lock_lock(u32 *);
void os_unfair_lock_unlock(u32 *);
_Bool os_unfair_lock_trylock(u32 *);

#define T0 mach_task_self_

struct head {
    u32 bits, size, to, reply, voucher;
    int id;
};

static u32 port(void) {
    u32 p;
    OK(mach_port_allocate(T0, 1, &p) == 0);
    OK(mach_port_insert_right(T0, p, p, 20) == 0);
    return p;
}

static int send(u32 to, int id, int v) {
    struct {
        struct head h;
        int v;
    } m = {{19, 28, to, 0, 0, id}, v};

    return mach_msg(&m, 1, 28, 0, 0, 0, 0);
}

struct got {
    struct head h;
    int v;
    u8 rest[200];
};

static int get(u32 p, struct got *g, u32 ms) {
    return mach_msg(g, 2 | 0x100, 0, sizeof *g, p, ms, 0);
}

static u64 number(const char *n) {
    u64 v = 0;
    size_t l = 8;
    return sysctlbyname(n, &v, &l, 0, 0) == 0 ? v : ~0ull;
}

static void machine(void) {
    u32 cores = number("hw.ncpu"), phys = number("hw.physicalcpu");
    OK(cores >= 1 && cores < 1024 && phys >= 1 && phys <= cores &&
       number("hw.logicalcpu") == cores && sysconf(58) == cores && sysconf(57) == cores);
    u64 mem = number("hw.memsize");
    OK(mem > 1ull << 30 && mem / 4096 == sysconf(200));
    OK(number("hw.pagesize") == 4096 && sysconf(29) == 4096 && vm_page_size == 4096 &&
       vm_page_mask == 4095);
    u64 line = number("hw.cachelinesize"), l1 = number("hw.l1dcachesize"),
        l2 = number("hw.l2cachesize"), l3 = number("hw.l3cachesize");
    OK(line == 64 && l1 >= 16384 && l2 > l1 && l3 > l2);
    char s[256];
    size_t n = 256;
    OK(sysctlbyname("machdep.cpu.brand_string", s, &n, 0, 0) == 0 && n == strlen(s) + 1);
    printf("%s, %u threads, %u cores, %llu MB, caches %llu %llu %llu KB\n", s, cores, phys,
           mem >> 20, l1 >> 10, l2 >> 10, l3 >> 10);
    n = 0;
    OK(sysctlbyname("kern.osproductversion", 0, &n, 0, 0) == 0 && n == 7);
    n = 3;
    OK(sysctlbyname("kern.osproductversion", s, &n, 0, 0) == -1 && errno == 12);
    n = 256;
    OK(sysctlbyname("hw.model", s, &n, 0, 0) == 0 && !strcmp(s, PROCESSOR));

    const char *none[] = {
        "hw.uuid",     "kern.uuid", "kern.bootsessionuuid", "hw.serialno", "sysctl.proc_translated",
        "no.such.name"};
    for (int i = 0; i < 6; i++) {
        n = 256;
        OK(sysctlbyname(none[i], s, &n, 0, 0) == -1 && errno == 2);
    }
    u8 id[16];
    Time w = {1, 0};
    OK(gethostuuid(id, &w) == -1 && errno == 45);
    int mib[4] = {6, 3};
    u32 v;
    n = 4;
    OK(sysctl(mib, 2, &v, &n, 0, 0) == 0 && v == cores && n == 4);
    mib[1] = 24;
    u64 q;
    n = 8;
    OK(sysctl(mib, 2, &q, &n, 0, 0) == 0 && q == mem);
    size_t k = 4;
    OK(sysctlnametomib("hw.physicalcpu", mib, &k) == 0);
    n = 4;
    OK(sysctl(mib, k, &v, &n, 0, 0) == 0 && v == phys);

    struct {
        u8 b[648];
    } kp;

    int who[4] = {1, 14, 1, getpid()};
    n = 648;
    OK(sysctl(who, 4, &kp, &n, 0, 0) == 0 && n == 648 && *(int *)(kp.b + 40) == getpid() &&
       !(*(int *)(kp.b + 32) & 0x800));
    u32 a[64], c = 12;
    OK(host_info(mach_host_self(), 1, a, &c) == 0 && c == 12 && a[6] == phys && a[8] == cores &&
       *(u64 *)(a + 10) == mem);
    c = 15;
    OK(host_statistics(mach_host_self(), 2, a, &c) == 0 && c == 15 && a[0] > 0 &&
       (u64)(a[0] + a[1] + a[2] + a[3]) * 4096 <= mem);
    c = 38;
    OK(host_statistics64(mach_host_self(), 4, a, &c) == 0 && c == 38 && a[0] > 0 &&
       (u64)a[0] * 4096 < mem);
    c = 4;
    OK(host_statistics(mach_host_self(), 3, a, &c) == 0 && c == 4 && a[2] > 0);
    u32 cpus, *l, m;
    OK(host_processor_info(mach_host_self(), 2, &cpus, &l, &m) == 0 && cpus == cores &&
       m == 4 * cores && l[2] > 0);
    OK(vm_deallocate(T0, (size_t)l, m * 4) == 0);
    size_t pg;
    OK(host_page_size(mach_host_self(), &pg) == 0 && pg == 4096);
    c = 12;
    OK(task_info(T0, 20, a, &c) == 0 && c == 12 && *(u64 *)(a + 2) > 1 << 20 &&
       *(u64 *)a >= *(u64 *)(a + 2));
    c = 38;
    memset(a, 0xff, sizeof a);
    OK(task_info(T0, 22, a, &c) == 0 && *(u64 *)(a + 36) > 1 << 16);
    u64 ti[12];
    OK(proc_pidinfo(getpid(), 4, 0, ti, 96) == 96 && ti[1] > 1 << 20);
    char path[4096];
    OK(proc_pidpath(getpid(), path, 4096) > 0 && strstr(path, "posix_mach"));

    static int all[1 << 16];
    int count = proc_listallpids(all, sizeof all);
    int found = 0;
    for (int i = 0; i < count; i++)
        found += all[i] == getpid();
    OK(found == 1 && proc_listallpids(0, 0) >= count);
    OK(proc_listallpids(all, 8) == 2);

    struct {
        char f[5][256];
    } u;

    OK(uname(&u) == 0 && !strcmp(u.f[0], "Darwin") && !strcmp(u.f[4], PROCESSOR));
    i64 ru[18];
    OK(getrusage(0, ru) == 0 && ru[4] > 1 << 20);
}

static void *later(void *p) {
    usleep(20000);
    send((u32)(long)p, 5, 55);
    return 0;
}

static void ports(void) {
    u32 a = port(), b = port(), ty;
    struct got g;
    OK(mach_port_type(T0, a, &ty) == 0 && ty == 0x30000);
    OK(send(a, 100, 1) == 0 && send(a, 101, 2) == 0);
    OK(get(a, &g, 0) == 0 && g.h.id == 100 && g.v == 1 && g.h.size == 28 && g.h.reply == a);
    OK(get(a, &g, 0) == 0 && g.h.id == 101);
    u64 t = mach_absolute_time();
    OK(get(a, &g, 20) == 0x10004003);
    t = mach_absolute_time() - t;
    OK(t >= 19 * MS && t < 100 * MS);
    OK(send(12345 << 8 | 0x30000003, 1, 1) == 0x10000003);
    Thread th;
    pthread_create(&th, 0, later, (void *)(long)a);
    OK(mach_msg(&g, 2, 0, sizeof g, a, 0, 0) == 0 && g.v == 55);
    pthread_join(th, 0);
    {
        struct {
            struct head h;
            int v;
        } m = {{19 | 20 << 8, 28, a, b, 0, 7}, 3};

        OK(mach_msg(&m, 1, 28, 0, 0, 0, 0) == 0);
        OK(mach_msg(&g, 2 | 3 << 24, 0, sizeof g, a, 0, 0) == 0 && g.h.to == b && g.h.reply == a);
        u32 *tr = (u32 *)((u8 *)&g + 28);
        OK(tr[1] == 52 && tr[5 + 5] == getpid() && tr[5 + 1] == getuid());
    }

    u32 set;
    OK(mach_port_allocate(T0, 3, &set) == 0);
    OK(mach_port_move_member(T0, a, set) == 0 && mach_port_move_member(T0, b, set) == 0);
    send(b, 9, 9);
    OK(get(set, &g, 0) == 0 && g.h.reply == b);
    int q = kqueue();
    struct kev64 k = {set, -8, 1}, e;
    Time none = {0, 0}, sec = {1, 0};
    OK(kevent64(q, &k, 1, &e, 1, 0, &none) == 0);
    send(a, 1, 1);
    OK(kevent64(q, 0, 0, &e, 1, 0, &sec) == 1 && e.filter == -8 && e.id == set && e.data == a);
    OK(get(set, &g, 0) == 0);
    OK(kevent64(q, 0, 0, &e, 1, 0, &none) == 0);
    close(q);

    struct {
        struct head h;
        u32 n;
        void *at;
        u32 flags, size;
        int pad;
    } m;

    char *big = malloc(100000);
    memset(big, 7, 100000);
    memset(&m, 0, sizeof m);
    m.h = (struct head){19 | 0x80000000, 28 + 16, a, 0, 0, 1};
    *(u32 *)((u8 *)&m + 24) = 1;
    *(void **)((u8 *)&m + 28) = big;
    *(u32 *)((u8 *)&m + 36) = 1 << 16 | 1 << 24;
    *(u32 *)((u8 *)&m + 40) = 100000;
    OK(mach_msg(&m, 1, 44, 0, 0, 0, 0) == 0);
    memset(big, 8, 100000);
    OK(get(a, &g, 0) == 0 && g.h.bits >> 31);
    char *in = *(char **)((u8 *)&g + 28);
    OK(in != big && in[0] == 7 && in[99999] == 7);
    vm_deallocate(T0, (size_t)in, 100000);
    free(big);
    OK(mach_port_request_notification(T0, a, 72, 0, b, 21, &ty) == 0);
    mach_port_destroy(T0, a);
    OK(get(b, &g, 100) == 0 && g.h.id == 72 && *(u32 *)((u8 *)&g + 32) == a);
    OK(send(a, 1, 1) == 0x10000003);
    u32 s;
    OK(bootstrap_look_up(bootstrap_port, "org.example.none", &s) == 1102);
    OK(bootstrap_check_in(bootstrap_port, "org.example.mine", &s) == 0 &&
       bootstrap_look_up(bootstrap_port, "org.example.mine", &ty) == 0 && ty == s);
    u32 n = 14;
    OK(task_get_exception_ports(T0, 0x1fe, a ? (u32[14]){0} : 0, &n, (u32[14]){0}, (int[14]){0},
                                (int[14]){0}) == 0 &&
       n == 0);
    OK(mig_get_reply_port() == mig_get_reply_port());
    OK(NDR_record == 1ull << 32);
    OK(strstr(mach_error_string(0x10000003), "invalid destination"));
}

static u32 sa, sb;
static _Atomic long sum;
static u32 word;
static u64 wide;

static void *pong(void *p) {
    for (int i = 0; i < 20000; i++) {
        semaphore_wait(sa);
        sum++;
        semaphore_signal(sb);
    }

    return 0;
}

static void *taker(void *p) {
    for (int i = 0; i < 20000; i++)
        semaphore_wait(sa);
    return 0;
}

static void *giver(void *p) {
    for (int i = 0; i < 20000; i++)
        semaphore_signal(sa);
    return 0;
}

static void *stuck(void *p) {
    return (void *)(long)semaphore_wait(sa);
}

static void *ul(void *p) {
    while (__atomic_load_n(&word, 5) == 0)
        __ulock_wait(1, &word, 0, 0);
    while (__atomic_load_n(&wide, 5) == 1ull << 40)
        __ulock_wait(5, &wide, 1ull << 40, 0);
    return (void *)1;
}

static void semaphores(void) {
    semaphore_create(T0, &sa, 0, 0);
    semaphore_create(T0, &sb, 0, 0);
    struct mts t = {0, 10000000};
    u64 t0 = mach_absolute_time();
    OK(semaphore_timedwait(sa, t) == 49);
    t0 = mach_absolute_time() - t0;
    OK(t0 >= 10 * MS && t0 < 50 * MS);
    Thread th[8];
    void *r;
    t0 = mach_absolute_time();
    pthread_create(th, 0, pong, 0);
    for (int i = 0; i < 20000; i++) {
        semaphore_signal(sa);
        semaphore_wait(sb);
    }
    pthread_join(th[0], 0);
    OK(sum == 20000);
    printf("semaphore there and back %llu ns\n", (mach_absolute_time() - t0) / 20000);
    for (int i = 0; i < 8; i++)
        pthread_create(th + i, 0, i & 1 ? taker : giver, 0);
    for (int i = 0; i < 8; i++)
        pthread_join(th[i], 0);
    t.ns = 0;
    OK(semaphore_timedwait(sa, t) == 49);
    for (int i = 0; i < 3; i++)
        pthread_create(th + i, 0, stuck, 0);
    usleep(20000);
    semaphore_signal_all(sa);
    for (int i = 0; i < 3; i++) {
        pthread_join(th[i], &r);
        OK(r == 0);
    }
    pthread_create(th, 0, stuck, 0);
    usleep(20000);
    OK(semaphore_destroy(T0, sa) == 0);
    pthread_join(th[0], &r);
    OK((long)r == 37);
    OK(semaphore_signal(sa) == 15);
    semaphore_destroy(T0, sb);
    wide = 1ull << 40;
    for (int i = 0; i < 4; i++)
        pthread_create(th + i, 0, ul, 0);
    usleep(10000);
    __atomic_store_n(&word, 1, 5);
    OK(__ulock_wake(0x101, &word, 0) == 0);
    usleep(10000);
    __atomic_store_n(&wide, 2ull << 40, 5);
    __ulock_wake(0x105, &wide, 0);
    for (int i = 0; i < 4; i++) {
        pthread_join(th[i], &r);
        OK(r);
    }
    u32 z = 3;
    OK(__ulock_wait(1 | 0x1000000, &z, 3, 5000) == -60);
    OK(__ulock_wait(1, &z, 3, 5000) == -1 && errno == 60);
    OK(__ulock_wait(1, &z, 4, 5000) >= 0);
    OK(__ulock_wake(1 | 0x1000000, &z, 0) == -2);
}

static _Atomic int stage;

#ifdef __aarch64__
#define PAUSE "yield"
#define KEEP_BUSY __asm__ volatile("mov x27, %0\n\tyield" : : "r"(0x1122334455667788) : "x27")

enum { GENERAL = 6, GENERAL_WORDS = 68, FLOATS = 17, FLOAT_WORDS = 132, UNIFIED = 1 };

enum { MARKED = 27, STACK = 31, PROGRAM = 32 };
#else
#define PAUSE "pause"
#define KEEP_BUSY __asm__ volatile("movabs $0x1122334455667788, %%r15; pause" ::: "r15")

enum { GENERAL = 4, GENERAL_WORDS = 42, FLOATS = 5, FLOAT_WORDS = 131, UNIFIED = 7 };

enum { MARKED = 15, STACK = 7, PROGRAM = 16 };
#endif

static __attribute__((noinline)) void spin(void) {
    stage = 1;
    while (stage == 1)
        KEEP_BUSY;
}

static void *spinner(void *p) {
    *(u32 *)p = mach_thread_self();
    pthread_setname_np("spinner");
    spin();
    return 0;
}

static void memory(void) {
    size_t a = 0;
    OK(vm_allocate(T0, &a, 10000, 1) == 0 && a && !(a & 4095));
    memset((void *)a, 1, 10000);
    u64 at = a + 5000, sz;
    u32 d = 0, n = 19, info[19];
    OK(mach_vm_region_recurse(T0, &at, &sz, &d, info, &n) == 0 && at <= a && at + sz >= a + 12288 &&
       (info[0] & 3) == 3);
    OK(vm_protect(T0, a, 4096, 0, 1) == 0);
    at = a;
    d = 0;
    n = 19;
    OK(mach_vm_region_recurse(T0, &at, &sz, &d, info, &n) == 0 && info[0] == 1);
    size_t f = a, got;
    OK(vm_allocate(T0, &f, 4096, 0) == 3);
    u8 buf[64];
    OK(vm_read_overwrite(T0, a, 64, (size_t)buf, &got) == 0 && got == 64 && buf[63] == 1);
    OK(vm_read_overwrite(T0, 0x1000, 64, (size_t)buf, &got) == 1);
    size_t o;
    u32 c;
    OK(mach_vm_read(T0, a, 5000, &o, &c) == 0 && c == 5000 && ((u8 *)o)[4999] == 1);
    vm_deallocate(T0, o, c);
    vm_deallocate(T0, a, 10000);
    u32 clk;
    host_get_clock_service(mach_host_self(), 0, &clk);
    u32 t[2];
    OK(clock_get_time(clk, t) == 0 && t[1] < 1000000000);
    u32 tb[2];
    mach_timebase_info(tb);
    u64 now = mach_absolute_time() * tb[0] / tb[1];
    i64 diff = now - (t[0] * 1000000000ull + t[1]);
    if (diff < 0 || diff >= 10 * MS)
        printf("clocks are %lld ns apart, base %u/%u\n", diff, tb[0], tb[1]);
    OK(diff >= 0 && diff < 10 * MS);
    u64 w = mach_absolute_time() + 5 * MS;
    mach_wait_until(w);
    now = mach_absolute_time();
    OK(now >= w && now < w + 20 * MS);
    u32 tid = 0;
    Thread th;
    pthread_create(&th, 0, spinner, &tid);
    while (stage != 1)
        usleep(100);
    usleep(20000);
    OK(tid == pthread_mach_thread_np(th) && pthread_from_mach_thread_np(tid) == th);
    u64 r[GENERAL_WORDS / 2];
    u32 k = GENERAL_WORDS;
    OK(thread_get_state(tid, GENERAL, r, &k) == 0 && k == GENERAL_WORDS &&
       r[MARKED] == 0x1122334455667788);
    OK(r[PROGRAM] >= (u64)spin && r[PROGRAM] < (u64)spin + 200);
    u64 top = (u64)pthread_get_stackaddr_np(th);
    OK(r[STACK] < top && r[STACK] > top - pthread_get_stacksize_np(th));
    u32 fl[FLOAT_WORDS];
    k = FLOAT_WORDS;
    OK(thread_get_state(tid, FLOATS, fl, &k) == 0 && k == FLOAT_WORDS);
#ifndef __aarch64__
    OK((fl[2] & 0xffff) == 0x37f);
#endif

    struct {
        u32 h[2];
        u64 r[GENERAL_WORDS / 2];
    } un;

    k = GENERAL_WORDS + 2;
    OK(thread_get_state(tid, UNIFIED, &un, &k) == 0 && un.h[0] == GENERAL &&
       un.r[MARKED] == r[MARKED]);
    u32 b[28];
    k = 10;
    OK(thread_info(tid, 3, b, &k) == 0 && k == 10 && b[6] == 1 && (b[0] || b[1] >= 10000));
    k = 6;
    u64 id;
    OK(thread_info(tid, 4, b, &k) == 0 && pthread_threadid_np(th, &id) == 0 && *(u64 *)b == id);
    k = 28;
    OK(thread_info(tid, 5, b, &k) == 0 && !strcmp((char *)(b + 12), "spinner"));
    char nm[64];
    OK(pthread_getname_np(th, nm, 64) == 0 && !strcmp(nm, "spinner"));
    u32 *l, cnt, hit = 0;
    OK(task_threads(T0, &l, &cnt) == 0 && cnt >= 2);
    for (u32 i = 0; i < cnt; i++)
        hit += l[i] == tid;
    OK(hit == 1);
    vm_deallocate(T0, (size_t)l, cnt * 4);
    stage = 2;
    pthread_join(th, 0);
    k = 10;
    int gone = 0;
    for (int i = 0; i < 200 && !gone; i++) {
        gone = thread_info(tid, 3, b, &k) == 4;
        usleep(1000);
    }
    OK(gone);
}

static Mutex mu = {{0x32AAABA7}};
static long cond[6] = {0x3CB0B1BB}, rw[25] = {0x2DA8B3B4}, once[2] = {0x30B1BCBA};
static u32 fair;
static long c1, c2, c3, ready, ended, runs;
static unsigned long key;

static void first(void) {
    runs++;
    usleep(1000);
}

static void bye(void *p) {
    __atomic_fetch_add(&ended, (long)p, 5);
}

static void *worker(void *p) {
    for (int i = 0; i < 64; i++) {
        OK(pthread_once(once, first) == 0);
        OK(runs == 1);
    }
    pthread_setspecific(key, (void *)1);
    for (int i = 0; i < 30000; i++) {
        pthread_mutex_lock(&mu);
        c1++;
        pthread_mutex_unlock(&mu);
        os_unfair_lock_lock(&fair);
        c2++;
        os_unfair_lock_unlock(&fair);
        if (i % 8 == 0) {
            pthread_rwlock_wrlock(rw);
            c3++;
            pthread_rwlock_unlock(rw);
        } else {
            pthread_rwlock_rdlock(rw);
            long a = c3;
            __asm__(PAUSE);
            OK(a == c3);
            pthread_rwlock_unlock(rw);
        }
    }

    return 0;
}

static void *waiter(void *p) {
    pthread_mutex_lock(&mu);
    while (!ready)
        pthread_cond_wait(cond, &mu);
    ready--;
    pthread_mutex_unlock(&mu);
    return 0;
}

static void *empty(void *p) {
    return p;
}

static void locks(void) {
    Thread t[8];
    OK(pthread_rwlock_rdlock(rw) == 0);
    OK(pthread_rwlock_rdlock(rw) == 0);
    OK(pthread_rwlock_unlock(rw) == 0);
    OK(pthread_rwlock_trywrlock(rw) == 16);
    OK(pthread_rwlock_unlock(rw) == 0);
    OK(pthread_rwlock_trywrlock(rw) == 0);
    OK(pthread_rwlock_unlock(rw) == 0);
    pthread_key_create(&key, bye);
    u64 t0 = mach_absolute_time();
    for (long i = 0; i < 8; i++)
        pthread_create(t + i, 0, worker, 0);
    for (int i = 0; i < 8; i++)
        pthread_join(t[i], 0);
    OK(c1 == 240000 && c2 == 240000 && c3 == 30000 && ended == 8);
    printf("locks under load %llu ms\n", (mach_absolute_time() - t0) / MS);
    for (int r = 0; r < 50; r++) {
        for (int i = 0; i < 8; i++)
            pthread_create(t + i, 0, waiter, 0);
        for (int i = 0; i < 8; i++) {
            pthread_mutex_lock(&mu);
            ready++;
            if (i & 1)
                pthread_cond_broadcast(cond);
            else
                pthread_cond_signal(cond);
            pthread_mutex_unlock(&mu);
        }

        for (int i = 0; i < 8; i++)
            pthread_join(t[i], 0);
        OK(ready == 0);
    }

    Time w = {0, 5000000};
    pthread_mutex_lock(&mu);
    t0 = mach_absolute_time();
    OK(pthread_cond_timedwait_relative_np(cond, &mu, &w) == 60);
    t0 = mach_absolute_time() - t0;
    OK(t0 >= 5 * MS && t0 < 40 * MS);
    pthread_mutex_unlock(&mu);
    long at[2];
    Mutex m2;
    pthread_mutexattr_init(at);
    pthread_mutexattr_settype(at, 2);
    pthread_mutex_init(&m2, at);
    OK(pthread_mutex_lock(&m2) == 0 && pthread_mutex_lock(&m2) == 0 &&
       pthread_mutex_unlock(&m2) == 0 && pthread_mutex_unlock(&m2) == 0);
    pthread_mutexattr_settype(at, 1);
    pthread_mutex_init(&m2, at);
    pthread_mutex_lock(&m2);
    OK(pthread_mutex_lock(&m2) == 11 && pthread_mutex_trylock(&m2) == 16);
    pthread_mutex_unlock(&m2);
    OK(pthread_mutex_unlock(&m2) == 1);
    OK(os_unfair_lock_trylock(&fair) && !os_unfair_lock_trylock(&fair));
    os_unfair_lock_unlock(&fair);
    t0 = mach_absolute_time();
    for (int i = 0; i < 1000000; i++) {
        pthread_mutex_lock(&mu);
        pthread_mutex_unlock(&mu);
    }
    u64 t1 = mach_absolute_time();
    for (int i = 0; i < 1000000; i++) {
        os_unfair_lock_lock(&fair);
        os_unfair_lock_unlock(&fair);
    }
    u64 t2 = mach_absolute_time();
    for (int i = 0; i < 2000; i++) {
        pthread_create(t, 0, empty, 0);
        pthread_join(t[0], 0);
    }
    u64 t3 = mach_absolute_time();
    i64 a[18], b[18];
    getrusage(0, a);
    for (int i = 0; i < 3000; i++) {
        pthread_create(t, 0, empty, 0);
        pthread_join(t[0], 0);
    }
    getrusage(0, b);
    OK(b[4] - a[4] < 4 << 20);
    printf("mutex %.1f ns, unfair lock %.1f ns, thread %llu us\n", (t1 - t0) / 1e6, (t2 - t1) / 1e6,
           (t3 - t2) / 2000000);
}

int main(void) {
    machine();
    printf("ports\n");
    ports();
    printf("semaphores\n");
    semaphores();
    printf("memory\n");
    memory();
    printf("locks\n");
    locks();
    printf(bad ? "%d bad\n" : "mach ok\n", bad);
    return bad != 0;
}
