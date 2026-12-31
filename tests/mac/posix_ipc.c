#include "posix.h"

extern u32 mach_task_self_;
extern u32 bootstrap_port;
extern char **environ;
extern const long _dispatch_source_type_mach_recv;

int getpid(void);
int kill(int, int);
int waitpid(int, int *, int);
int pipe(int *);
int close(int);
int kqueue(void);
int posix_spawn(int *, const char *, void *, void *, char *const *, char *const *);
int _NSGetExecutablePath(char *, u32 *);
int mach_port_allocate(u32, u32, u32 *);
int mach_port_insert_right(u32, u32, u32, u32);
int mach_port_deallocate(u32, u32);
int mach_port_mod_refs(u32, u32, u32, int);
int mach_port_type(u32, u32, u32 *);
int mach_port_insert_member(u32, u32, u32);
int mach_port_request_notification(u32, u32, int, u32, u32, u32, u32 *);
int mach_msg(void *, u32, u32, u32, u32, u32, u32);
int bootstrap_look_up(u32, const char *, u32 *);
int bootstrap_check_in(u32, const char *, u32 *);
int pid_for_task(u32, int *);
int task_threads(u32, u32 **, u32 *);
int mach_vm_read(u32, u64, u64, size_t *, u32 *);

struct kev64 {
    u64 id;
    short filter;
    u16 flags;
    u32 fflags;
    i64 data;
    u64 user, ext[2];
};

int kevent64(int, const struct kev64 *, int, struct kev64 *, int, u32, const Time *);
void *dispatch_source_create(const void *, size_t, size_t, void *);
void *dispatch_get_global_queue(long, size_t);
void dispatch_source_set_event_handler_f(void *, void (*)(void *));
void dispatch_resume(void *);
void dispatch_set_context(void *, void *);
void dispatch_source_cancel(void *);

#define T0 mach_task_self_

struct head {
    u32 bits, size, to, reply, voucher;
    int id;
};

struct got {
    struct head h;
    u8 rest[70000];
};

static struct got g;

#pragma pack(push, 4)

struct big {
    struct head h;
    u32 n;
    u32 name, pad;
    u16 pad2;
    u8 disp, type;
    void *at;
    u8 free, copy, pad3, type2;
    u32 size;
    int v;
};

#pragma pack(pop)

static u32 port(u32 k) {
    u32 p;
    OK(mach_port_allocate(T0, k, &p) == 0);
    return p;
}

static int put(u32 to, u32 how, u32 reply, u32 rhow, int id) {
    struct head h = {how | rhow << 8, 24, to, reply, 0, id};
    return mach_msg(&h, 1, 24, 0, 0, 0, 0);
}

static int get(u32 p, u32 ms) {
    memset(&g, 0, 300);
    return mach_msg(&g, 2 | 0x100 | 3 << 24, 0, sizeof g, p, ms, 0);
}

static int right(u32 to, u32 name, u32 disp, size_t mem, int id) {
    struct big b = {{19 | 1u << 31, sizeof b, to, 0, 0, id},
                    2,
                    name,
                    0,
                    0,
                    disp,
                    0,
                    malloc(mem),
                    0,
                    0,
                    0,
                    1,
                    mem,
                    77};
    memset(b.at, id, mem);
    int e = mach_msg(&b, 1, sizeof b, 0, 0, 0, 0);
    free(b.at);
    return e;
}

static int child(const char *name) {
    u32 up, mine = port(1), none, ty;
    OK(bootstrap_look_up(bootstrap_port, name, &up) == 0);
    OK(bootstrap_check_in(bootstrap_port, name, &none) == 1103);
    OK(right(up, mine, 20, 300000, 5) == 0);
    OK(get(mine, 5000) == 0 && g.h.id == 6 && (g.h.bits & 31) == 18);
    OK(mach_port_type(T0, g.h.reply ? g.h.to : 0, &ty) == 0 && ty == 0x40000);
    OK(put(g.h.to, 18, 0, 0, 7) == 0);
    OK(put(g.h.to, 18, 0, 0, 7) != 0);
    OK(get(mine, 5000) == 0 && g.h.id == 8);
    struct big *b = (void *)&g;
    u32 given = b->name;
    OK(mach_port_type(T0, given, &ty) == 0 && (ty & 0x20000));
    OK(get(given, 5000) == 0 && g.h.id == 9);
    OK(get(given, 5000) == 0 && g.h.id == 10);
    OK(get(mine, 5000) == 0 && g.h.id == 11);
    u32 other = ((struct big *)&g)->name;
    int pid = 0;
    size_t o;
    u32 c, *l;
    OK(pid_for_task(other, &pid) == 0 && pid && pid != getpid());
    OK(task_threads(other, &l, &c) != 0 && mach_vm_read(other, 0x100000000ull, 16, &o, &c) != 0);
    OK(right(up, up, 19, 10, 12) == 0);
    for (int i = 0; i < 20000; i++) {
        int e = mach_msg(&g, 2, 0, sizeof g, mine, 0, 0), id = g.h.id,
            f = e ? 0 : put(g.h.to, 18, 0, 0, i);
        if (e || f || id != i) {
            printf("child stops at %d: %x %x, message %d to %x\n", i, e, f, id, g.h.to);
            bad++;
            break;
        }
    }

    OK(get(mine, 5000) == 0 && g.h.id == 13);
    if (bad)
        return 1;
    OK(put(up, 19, mine, 20, 14) == 0);
    u32 last = port(1), note = port(1), was;
    mach_port_request_notification(T0, last, 70, 0, note, 21, &was);
    OK(right(up, last, 20, 10, 15) == 0);
    OK(get(note, 10000) == 0 && g.h.id == 70);
    OK(get(mine, 5000) == 0 && g.h.id == 16);
    OK(put(up, 19, 0, 0, bad ? 99 : 17) == 0);
    usleep(100000000);
    return 0;
}

static _Atomic int came;
static u32 dport;

static void on(void *p) {
    static struct got d;
    if (mach_msg(&d, 2 | 0x100, 0, sizeof d, dport, 0, 0) == 0)
        came = d.h.id;
}

static void bench(const char *w) {
    u32 p = port(1);
    u64 t0 = mach_absolute_time();
    for (int i = 0; i < 300000; i++) {
        put(p, 20, 0, 0, i);
        mach_msg(&g, 2, 0, sizeof g, p, 0, 0);
    }
    printf("inside one process, %s: %llu ns\n", w, (mach_absolute_time() - t0) / 300000);
}

int main(int argc, char **argv) {
    if (argc != 3)
        bench("before");
    if (argc == 2)
        return 0;
    if (argc == 3)
        return child(argv[2]);
    char name[100], self[1024];
    u32 n = 1024, srv, ty, was;
    _NSGetExecutablePath(self, &n);
    snprintf(name, 100, "org.example.test.handshake.%d.%llu.with-a-long-name-as-they-are-used",
             getpid(), mach_absolute_time());
    OK(bootstrap_look_up(bootstrap_port, name, &srv) == 1102);
    OK(bootstrap_check_in(bootstrap_port, name, &srv) == 0);
    u32 set = port(3), note = port(1);
    OK(mach_port_insert_member(T0, srv, set) == 0 && mach_port_insert_member(T0, note, set) == 0);
    int q = kqueue();
    struct kev64 k = {set, -8, 1}, e;
    Time ten = {10, 0}, zero = {0, 0};
    OK(kevent64(q, &k, 1, &e, 1, 0, &zero) == 0);
    int pid, st;
    char *av[] = {self, "child", name, 0};
    OK(posix_spawn(&pid, self, 0, 0, av, environ) == 0);
    OK(kevent64(q, 0, 0, &e, 1, 0, &ten) == 1 && e.id == set && e.data == srv);
    OK(get(set, 5000) == 0 && g.h.id == 5 && g.h.reply == srv);
    struct big *b = (void *)&g;
    u32 kid = b->name;
    u8 *m = b->at;
    OK(b->disp == 17 && b->v == 77 && b->size == 300000 && m[0] == 5 && m[299999] == 5);
    OK(*(u32 *)((u8 *)&g + sizeof *b + 40) == pid);
    OK(mach_port_type(T0, kid, &ty) == 0 && ty == 0x10000);
    u32 ans = port(1);
    OK(put(kid, 19, ans, 21, 6) == 0);
    OK(get(ans, 5000) == 0 && g.h.id == 7);
    u32 give = port(1);
    OK(mach_port_insert_right(T0, give, give, 20) == 0 && put(give, 19, 0, 0, 9) == 0);
    OK(right(kid, give, 16, 10, 8) == 0);
    OK(mach_port_type(T0, give, &ty) == 0 && ty == 0x10000);
    OK(put(give, 19, 0, 0, 10) == 0);
    OK(right(kid, T0, 19, 10, 11) == 0);
    OK(get(set, 5000) == 0 && g.h.id == 12 && ((struct big *)&g)->name == srv);
    u64 t0 = mach_absolute_time();
    for (int i = 0; i < 20000; i++) {
        int e = put(kid, 19, ans, 21, i),
            f = e ? 0 : mach_msg(&g, 2 | 0x100, 0, sizeof g, ans, 5000, 0);
        if (e || f || g.h.id != i) {
            printf("parent stops at %d: %x %x, message %d\n", i, e, f, g.h.id);
            bad++;
            break;
        }
    }

    printf("to another process and back %llu ns\n", (mach_absolute_time() - t0) / 20000);
    OK(put(kid, 19, 0, 0, 13) == 0);
    OK(get(set, 5000) == 0 && g.h.id == 14 && g.h.to == kid);
    mach_port_deallocate(T0, g.h.to);
    OK(get(set, 5000) == 0 && g.h.id == 15);
    OK(mach_port_deallocate(T0, ((struct big *)&g)->name) == 0);
    dport = port(1);
    void *s = dispatch_source_create(&_dispatch_source_type_mach_recv, dport, 0,
                                     dispatch_get_global_queue(0, 0));
    OK(s);
    dispatch_source_set_event_handler_f(s, on);
    dispatch_resume(s);
    OK(mach_port_insert_right(T0, dport, dport, 20) == 0 && put(dport, 20, 0, 0, 21) == 0);
    for (int i = 0; i < 1000 && came != 21; i++)
        usleep(1000);
    OK(came == 21);
    dispatch_source_cancel(s);
    OK(mach_port_request_notification(T0, kid, 72, 0, note, 21, &was) == 0);
    OK(put(kid, 19, ans, 21, 16) == 0);
    OK(get(set, 5000) == 0 && g.h.id == 17);
    OK(kevent64(q, 0, 0, &e, 1, 0, &zero) == 0);
    kill(pid, 9);
    OK(kevent64(q, 0, 0, &e, 1, 0, &ten) == 1 && e.data == note);
    OK(get(set, 5000) == 0 && g.h.id == 72 && *(u32 *)((u8 *)&g + 32) == kid);
    OK(get(ans, 5000) == 0 && g.h.id == 71);
    OK(put(kid, 19, 0, 0, 1) == 0x10000003);
    OK(waitpid(pid, &st, 0) == pid && st == 9);
    OK(get(set, 20) == 0x10004003);
    bench("after");
    printf(bad ? "%d bad\n" : "ipc ok\n", bad);
    return bad != 0;
}
