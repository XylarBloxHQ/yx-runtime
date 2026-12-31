typedef unsigned long size_t;
typedef unsigned long long u64;
typedef long long i64;

typedef struct {
    long s, ns;
} Time;

int printf(const char *, ...);
int strcmp(const char *, const char *);
void *malloc(size_t);
void free(void *);
int usleep(unsigned);
int pipe(int *);
long write(int, const void *, size_t);
long read(int, void *, size_t);
int close(int);
void exit(int) __attribute__((noreturn));
u64 mach_absolute_time(void);
int pthread_main_np(void);
int memcmp(const void *, const void *, size_t);
int clock_gettime(int, Time *);

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (id)new;
- (void)dealloc;
- (_Bool)isKindOfClass:(Class)c;
@end

@interface OS_dispatch_queue : NSObject
@end

@interface OS_dispatch_data : NSObject
- (size_t)length;
- (const void *)bytes;
@end

typedef OS_dispatch_queue *Q;
typedef id Obj;
typedef void (^Block)(void);
typedef void (*Fn)(void *);

#define NEW __attribute__((ns_returns_retained))

extern Q NEW dispatch_queue_create(const char *, Obj);
extern Q create2(const char *, Obj, Q) __asm__("_dispatch_queue_create_with_target$V2") NEW;
extern Q dispatch_get_global_queue(long, size_t);

struct any {
    long x;
};

extern struct any _dispatch_main_q;
extern struct any _dispatch_queue_attr_concurrent;

extern const char *dispatch_queue_get_label(Q);
extern Obj dispatch_queue_attr_make_initially_inactive(Obj);
extern Obj dispatch_queue_attr_make_with_qos_class(Obj, unsigned, int);
extern void dispatch_async(Q, Block);
extern void dispatch_sync(Q, Block);
extern void dispatch_barrier_async(Q, Block);
extern void dispatch_barrier_sync(Q, Block);
extern void dispatch_async_f(Q, void *, Fn);
extern void dispatch_sync_f(Q, void *, Fn);
extern void dispatch_after(u64, Q, Block);
extern void dispatch_after_f(u64, Q, void *, Fn);
extern void dispatch_once(long *, Block);
extern void dispatch_once_f(long *, void *, Fn);
extern void dispatch_apply(size_t, Q, void (^)(size_t));
extern u64 dispatch_time(u64, i64);
extern u64 dispatch_walltime(const Time *, i64);
extern Obj NEW dispatch_group_create(void);
extern void dispatch_group_enter(Obj);
extern void dispatch_group_leave(Obj);
extern void dispatch_group_async(Obj, Q, Block);
extern void dispatch_group_notify(Obj, Q, Block);
extern long dispatch_group_wait(Obj, u64);
extern Obj NEW dispatch_semaphore_create(long);
extern long dispatch_semaphore_wait(Obj, u64);
extern long dispatch_semaphore_signal(Obj);
extern void dispatch_set_context(Obj, void *);
extern void *dispatch_get_context(Obj);
extern void dispatch_set_finalizer_f(Obj, Fn);
extern void dispatch_suspend(Obj);
extern void dispatch_resume(Obj);
extern void dispatch_activate(Obj);
extern void dispatch_queue_set_specific(Q, const void *, void *, Fn);
extern void *dispatch_get_specific(const void *);
extern void dispatch_set_target_queue(Obj, Q);
extern void dispatch_main(void) __attribute__((noreturn));

typedef struct {
    long x;
} Kind;

extern const Kind _dispatch_source_type_timer;
extern const Kind _dispatch_source_type_read;
extern const Kind _dispatch_source_type_data_add;

extern Obj NEW dispatch_source_create(const Kind *, size_t, size_t, Q);
extern void dispatch_source_set_event_handler(Obj, Block);
extern void dispatch_source_set_cancel_handler(Obj, Block);
extern void dispatch_source_set_timer(Obj, u64, u64, u64);
extern void dispatch_source_cancel(Obj);
extern void dispatch_source_merge_data(Obj, size_t);
extern size_t dispatch_source_get_data(Obj);
extern OS_dispatch_data *NEW dispatch_data_create(const void *, size_t, Q, Block);
extern OS_dispatch_data *NEW dispatch_data_create_concat(Obj, Obj);
extern OS_dispatch_data *NEW dispatch_data_create_subrange(Obj, size_t, size_t);
extern OS_dispatch_data *NEW dispatch_data_create_map(Obj, const void **, size_t *);
extern size_t dispatch_data_get_size(Obj);
extern _Bool dispatch_data_apply(Obj, _Bool (^)(Obj, size_t, const void *, size_t));

extern const Block _dispatch_data_destructor_free;

#define NEVER (~0ull)
#define MS 1000000ll
#define main_q ((__bridge Q)(void *)&_dispatch_main_q)
#define WIDE ((__bridge Obj)(void *)&_dispatch_queue_attr_concurrent)

static int bad;
static _Atomic int n_dealloc, n_final, n_once;
static _Atomic long total;

#define OK(c)                                           \
    do {                                                \
        if (!(c)) {                                     \
            bad++;                                      \
            printf("FAIL line %d: %s\n", __LINE__, #c); \
        }                                               \
    } while (0)

@interface Thing : NSObject
@end

@implementation Thing

- (void)dealloc {
    n_dealloc++;
}

@end

static void add(void *p) {
    total += (long)p;
}

static void fin(void *p) {
    n_final += (int)(long)p;
}

static void once_f(void *p) {
    n_once += (int)(long)p;
}

static long wait_for(_Atomic int *v, int want) {
    for (int i = 0; i < 2000 && *v != want; i++)
        usleep(1000);
    return *v == want;
}

int main(void) {
    Q serial = dispatch_queue_create("one", 0), wide = dispatch_queue_create("many", WIDE),
      global = dispatch_get_global_queue(0, 0);
    Obj g = dispatch_group_create();
    OK(!strcmp(dispatch_queue_get_label(serial), "one"));
    OK(!strcmp(dispatch_queue_get_label(0), "com.apple.main-thread"));

    __block long last = -1, wrong = 0;
    for (long i = 0; i < 20000; i++)
        dispatch_group_async(g, serial, ^{
            if (last != i - 1)
                wrong++;
            last = i;
        });
    OK(dispatch_group_wait(g, NEVER) == 0);
    OK(last == 19999 && wrong == 0);

    __block long count = 0;
    Block move = ^{ count += 0; };
    dispatch_apply(8, global, ^(size_t t) {
        for (int i = 0; i < 5000; i++) {
            if (i & 1)
                dispatch_sync(serial, ^{ count++; });
            else
                dispatch_async(serial, ^{ count++; });
        }
    });

    dispatch_sync(serial, ^{});
    OK(count == 40000);

    dispatch_async_f(serial, (void *)5, add);
    dispatch_sync_f(serial, (void *)6, add);
    OK(total == 11);

    __block long value = 0;
    __block _Atomic int inside = 0, most = 0, torn = 0;
    for (int i = 0; i < 3000; i++) {
        if (i % 10 == 0)
            dispatch_barrier_async(wide, ^{
                if (inside)
                    torn++;
                value++;
            });
        else
            dispatch_group_async(g, wide, ^{
                int k = ++inside;
                if (k > most)
                    most = k;
                for (volatile int z = 0; z < 2000; z++) {}
                inside--;
            });
    }

    dispatch_group_wait(g, NEVER);
    dispatch_barrier_sync(wide, ^{ OK(value == 300); });
    OK(torn == 0);
    OK(most > 1);

    Q low = dispatch_queue_create("low", 0), a = create2("a", 0, low), b = create2("b", WIDE, low);
    __block long shared = 0;
    move = ^{ shared += 0; };
    dispatch_apply(6, global, ^(size_t t) {
        for (int i = 0; i < 2000; i++) {
            Q q = t & 1 ? a : b;
            if (i % 3)
                dispatch_group_async(g, q, ^{ shared++; });
            else
                dispatch_sync(q, ^{ shared++; });
        }
    });

    dispatch_group_wait(g, NEVER);
    OK(shared == 12000);

    Obj gate = dispatch_semaphore_create(0), done = dispatch_semaphore_create(0);
    for (int i = 0; i < 40; i++)
        dispatch_async(global, ^{
            dispatch_semaphore_wait(gate, NEVER);
            dispatch_semaphore_signal(done);
        });
    dispatch_async(global, ^{
        for (int i = 0; i < 40; i++)
            dispatch_semaphore_signal(gate);
    });
    for (int i = 0; i < 40; i++)
        OK(dispatch_semaphore_wait(done, dispatch_time(0, 3000 * MS)) == 0);
    int p[2];
    pipe(p);
    int p0 = p[0], p1 = p[1];
    for (int i = 0; i < 20; i++)
        dispatch_async(global, ^{
            char c;
            read(p0, &c, 1);
            dispatch_semaphore_signal(done);
        });
    dispatch_async(global, ^{ write(p1, "12345678901234567890", 20); });
    for (int i = 0; i < 20; i++)
        OK(dispatch_semaphore_wait(done, dispatch_time(0, 3000 * MS)) == 0);

    u64 t0 = mach_absolute_time();
    OK(dispatch_semaphore_wait(done, dispatch_time(0, 20 * MS)) != 0);
    u64 took = mach_absolute_time() - t0;
    OK(took >= 20 * MS && took < 60 * MS);
    t0 = mach_absolute_time();
    OK(dispatch_semaphore_wait(done, dispatch_walltime(0, 15 * MS)) != 0);
    took = mach_absolute_time() - t0;
    OK(took >= 14 * MS && took < 60 * MS);
    OK(dispatch_semaphore_wait(done, 0) != 0);
    dispatch_group_enter(g);
    OK(dispatch_group_wait(g, dispatch_time(0, 5 * MS)) != 0);
    dispatch_group_leave(g);
    OK(dispatch_group_wait(g, 0) == 0);

    Obj lock = dispatch_semaphore_create(1);
    __block long guarded = 0;
    dispatch_apply(8, global, ^(size_t t) {
        for (int i = 0; i < 20000; i++) {
            dispatch_semaphore_wait(lock, NEVER);
            guarded++;
            dispatch_semaphore_signal(lock);
        }
    });

    OK(guarded == 160000);

    static long once[50];
    for (int k = 0; k < 50; k++)
        dispatch_apply(8, global, ^(size_t t) {
            if (once[k] != ~0l)
                dispatch_once(&once[k], ^{
                    usleep(100);
                    n_once++;
                });
            OK(n_once > k);
        });
    OK(n_once == 50);
    static long once2;
    dispatch_once_f(&once2, (void *)7, once_f);
    dispatch_once_f(&once2, (void *)7, once_f);
    OK(n_once == 57);

    t0 = mach_absolute_time();
    __block _Atomic u64 at1 = 0, at2 = 0;
    dispatch_group_enter(g);
    dispatch_group_enter(g);
    dispatch_after(dispatch_time(0, 30 * MS), serial, ^{
        at2 = mach_absolute_time();
        dispatch_group_leave(g);
    });
    dispatch_after(dispatch_time(0, 10 * MS), serial, ^{
        at1 = mach_absolute_time();
        dispatch_group_leave(g);
    });
    OK(dispatch_group_wait(g, dispatch_time(0, 1000 * MS)) == 0);
    OK(at1 - t0 >= 10 * MS && at1 - t0 < 25 * MS);
    OK(at2 - t0 >= 30 * MS && at2 - t0 < 45 * MS);
    printf("after 10 ms came %.3f ms late, after 30 ms %.3f ms late\n", (at1 - t0 - 10 * MS) / 1e6,
           (at2 - t0 - 30 * MS) / 1e6);

    @autoreleasepool {
        for (int i = 0; i < 100; i++) {
            Thing *t = [Thing new];
            dispatch_group_async(g, i & 1 ? serial : wide, ^{ (void)t; });
        }
    }

    dispatch_group_wait(g, NEVER);
    OK(wait_for(&n_dealloc, 100));
    {
        Q q = dispatch_queue_create("gone", 0);
        dispatch_set_context(q, (void *)3);
        dispatch_set_finalizer_f(q, fin);
        OK(dispatch_get_context(q) == (void *)3);
        dispatch_async(q, ^{ usleep(2000); });
    }

    OK(wait_for(&n_final, 3));

    __block _Atomic int ran = 0;
    dispatch_suspend(serial);
    dispatch_async(serial, ^{ ran++; });
    usleep(5000);
    OK(ran == 0);
    dispatch_resume(serial);
    dispatch_sync(serial, ^{});
    OK(ran == 1);
    Q idle = dispatch_queue_create("idle", dispatch_queue_attr_make_initially_inactive(0));
    dispatch_async(idle, ^{ ran++; });
    usleep(5000);
    OK(ran == 1);
    dispatch_activate(idle);
    dispatch_sync(idle, ^{});
    OK(ran == 2);
    static char key;
    dispatch_queue_set_specific(low, &key, (void *)77, 0);
    __block void *got = 0;
    dispatch_sync(a, ^{ got = dispatch_get_specific(&key); });
    OK(got == (void *)77);
    OK(dispatch_get_specific(&key) == 0);
    __block _Bool named = 0;
    dispatch_sync(a, ^{ named = !strcmp(dispatch_queue_get_label(0), "a"); });
    OK(named);

    char *m = malloc(6);
    for (int i = 0; i < 6; i++)
        m[i] = 'a' + i;
    __block int freed = 0;
    Obj d1 = dispatch_data_create(m, 6, serial, _dispatch_data_destructor_free), d2;
    static const char text[] = "XYZ";
    @autoreleasepool {
        d2 = dispatch_data_create(text, 3, serial, ^{ freed++; });
        OS_dispatch_data *both = dispatch_data_create_concat(d1, d2),
                         *mid = dispatch_data_create_subrange(both, 4, 4);
        OK(dispatch_data_get_size(both) == 9 && dispatch_data_get_size(mid) == 4);
        __block int parts = 0;
        dispatch_data_apply(mid, ^_Bool(Obj r, size_t off, const void *q, size_t n) {
            parts++;
            OK(n == 2 && off == (parts - 1) * 2);
            return 1;
        });

        OK(parts == 2);
        const void *q;
        size_t n;
        Obj map = dispatch_data_create_map(mid, &q, &n);
        OK(n == 4 && !memcmp(q, "efXY", 4));
        OK([both length] == 9 && !memcmp([both bytes], "abcdefXYZ", 9));
        map = 0;
        d2 = 0;
    }

    dispatch_sync(serial, ^{});
    OK(freed == 1);

    __block _Atomic int ticks = 0, stopped = 0;
    Obj timer = dispatch_source_create(&_dispatch_source_type_timer, 0, 0, serial);
    dispatch_source_set_timer(timer, dispatch_time(0, 5 * MS), 5 * MS, 0);
    __weak Obj wt = timer;
    dispatch_source_set_event_handler(timer, ^{ ticks += dispatch_source_get_data(wt); });
    dispatch_source_set_cancel_handler(timer, ^{ stopped++; });
    usleep(12000);
    OK(ticks == 0);
    dispatch_resume(timer);
    usleep(50000);
    OK(ticks >= 8 && ticks <= 14);
    dispatch_source_cancel(timer);
    OK(wait_for(&stopped, 1));
    int seen = ticks;
    usleep(15000);
    OK(ticks == seen);
    __block _Atomic int bytes = 0;
    int r[2];
    pipe(r);
    int r0 = r[0];
    Obj rs = dispatch_source_create(&_dispatch_source_type_read, r0, 0, serial);
    dispatch_source_set_event_handler(rs, ^{
        char c[64];
        bytes += read(r0, c, 64);
    });
    dispatch_resume(rs);
    usleep(3000);
    write(r[1], "hello", 5);
    OK(wait_for(&bytes, 5));
    write(r[1], "you", 3);
    OK(wait_for(&bytes, 8));
    dispatch_source_cancel(rs);
    Obj sum = dispatch_source_create(&_dispatch_source_type_data_add, 0, 0, global);
    __block _Atomic int got_sum = 0;
    __weak Obj ws = sum;
    dispatch_source_set_event_handler(sum, ^{ got_sum += dispatch_source_get_data(ws); });
    dispatch_resume(sum);
    for (int i = 0; i < 1000; i++)
        dispatch_source_merge_data(sum, 2);
    OK(wait_for(&got_sum, 2000));

    t0 = mach_absolute_time();
    for (int i = 0; i < 200000; i++)
        dispatch_sync(serial, ^{ count++; });
    u64 t1 = mach_absolute_time();
    for (int k = 0; k < 20; k++) {
        for (int i = 0; i < 10000; i++)
            dispatch_async(serial, ^{ count++; });
        dispatch_sync(serial, ^{});
    }

    u64 t2 = mach_absolute_time();
    printf("sync %.0f ns, async %.0f ns\n", (t1 - t0) / 2e5, (t2 - t1) / 2e5);

    __block int order = 0;
    OK(pthread_main_np());
    dispatch_async(main_q, ^{
        OK(pthread_main_np());
        OK(order++ == 0);
        dispatch_async(main_q, ^{ OK(order++ == 2); });
    });

    dispatch_async(global, ^{
        dispatch_sync(main_q, ^{
            OK(pthread_main_np());
            order++;
        });
        dispatch_after(dispatch_time(0, 20 * MS), main_q, ^{
            OK(order == 3);
            dispatch_group_notify(g, main_q, ^{
                printf(bad ? "gcd: %d problems\n" : "gcd ok\n", bad);
                exit(bad != 0);
            });
        });
    });

    usleep(20000);
    dispatch_main();
}
