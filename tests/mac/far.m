typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned u32;
typedef unsigned long size_t;
typedef long ssize_t;

int socket(int, int, int);
int connect(int, const void *, u32);
int close(int);
int atoi(const char *);
int printf(const char *, ...);
int usleep(u32);
void *memcpy(void *, const void *, size_t);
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

ssize_t sendmsg(int, const struct msg *, int);
ssize_t recvmsg(int, struct msg *, int);
u32 arc4random(void);

struct addr {
    u8 len, family;
    u16 port;
    u32 ip;
    u8 zero[8];
};

static struct addr at(int port) {
    struct addr a = {16, 2, (u16)(port >> 8 | port << 8), 0x0100007f};
    return a;
}

static void ask(int port, int wait) {
    int s = socket(2, 2, 17);
    struct addr a = at(port), b;
    u32 n = 16, id = arc4random();
    u8 q[20] = {0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42}, r[100];
    memcpy(q + 8, &id, 4);
    sendto(s, q, 20, 0, &a, 16);
    if (wait)
        recvfrom(s, r, 100, 0, &b, &n);
    close(s);
}

static void game(int port, int tied, int packets) {
    int s = socket(2, 2, 17);
    struct addr a = at(port), b;
    u8 d[1200] = {0x85, 1, 2, 3};
    struct iov v = {d, 40}, w = {d, 1200};
    struct msg o = {tied ? 0 : &a, tied ? 0 : 16, &v, 1}, i = {&b, 16, &w, 1};
    if (tied)
        connect(s, &a, 16);
    for (int k = 0; k < packets; k++) {
        sendmsg(s, &o, 0);
        i.namelen = 16;
        recvmsg(s, &i, 0);
    }

    close(s);
}

int main(int c, char **v) {
    for (int k = 0; k < 3; k++)
        ask(3478, 1);
    ask(3479, 0);
    game(atoi(v[1]), 0, 260);
    game(atoi(v[2]), 1, 260);
    game(atoi(v[3]), 0, 60);
    printf("far done\n");
    usleep(400000);
    return 0;
}
