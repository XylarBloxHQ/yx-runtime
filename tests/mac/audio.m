typedef unsigned int u32;
typedef int i32;
typedef unsigned long long u64;
typedef short i16;
typedef unsigned char u8;

int printf(const char *, ...);
int memcmp(const void *, const void *, unsigned long);
void *memset(void *, int, unsigned long);
double sin(double);
double log10(double);
int usleep(u32);
int atoi(const char *);
char *getenv(const char *);

struct ts {
    long s, ns;
};

int clock_gettime(int, struct ts *);
u64 mach_absolute_time(void);

@interface Text
- (const char *)UTF8String;
@end

typedef struct {
    double rate;
    u32 id, flags, packet, per_packet, frame, ch, bits, pad;
} Fmt;

typedef struct {
    u32 sel, scope, elem;
} Addr;

typedef struct {
    u32 ch, size;
    void *p;
} Buf;

typedef struct {
    u32 n;
    Buf b[8];
} List;

typedef struct {
    double sample;
    u64 host;
    double scale;
    u64 word;
    u32 smpte[6], flags, pad;
} Stamp;

typedef struct {
    u32 kind, sub, maker, flags, mask;
} Desc;

typedef struct {
    void *f, *ctx;
} Cb;

u64 AudioGetCurrentHostTime(void);
u64 AudioConvertHostTimeToNanos(u64);
u8 AudioObjectHasProperty(u32, const Addr *);
i32 AudioObjectIsPropertySettable(u32, const Addr *, u8 *);
i32 AudioObjectGetPropertyDataSize(u32, const Addr *, u32, const void *, u32 *);
i32 AudioObjectGetPropertyData(u32, const Addr *, u32, const void *, u32 *, void *);
i32 AudioObjectSetPropertyData(u32, const Addr *, u32, const void *, u32, const void *);

typedef i32 (*Listen)(u32, u32, const Addr *, void *);

i32 AudioObjectAddPropertyListener(u32, const Addr *, Listen, void *);
i32 AudioObjectRemovePropertyListener(u32, const Addr *, Listen, void *);

typedef i32 (*Io)(u32, const Stamp *, const List *, const Stamp *, List *, const Stamp *, void *);

i32 AudioDeviceCreateIOProcID(u32, Io, void *, void **);
i32 AudioDeviceDestroyIOProcID(u32, void *);
i32 AudioDeviceStart(u32, void *);
i32 AudioDeviceStop(u32, void *);
void *AudioComponentFindNext(void *, const Desc *);
i32 AudioComponentInstanceNew(void *, void **);
i32 AudioComponentInstanceDispose(void *);
i32 AudioUnitSetProperty(void *, u32, u32, u32, const void *, u32);
i32 AudioUnitGetProperty(void *, u32, u32, u32, void *, u32 *);
i32 AudioUnitInitialize(void *);
i32 AudioUnitUninitialize(void *);
i32 AudioOutputUnitStart(void *);
i32 AudioOutputUnitStop(void *);
i32 AudioUnitRender(void *, u32 *, const Stamp *, u32, u32, List *);

typedef i32 (*Feed)(void *, u32 *, List *, void **, void *);

i32 AudioConverterNew(const Fmt *, const Fmt *, void **);
i32 AudioConverterDispose(void *);
i32 AudioConverterReset(void *);
i32 AudioConverterFillComplexBuffer(void *, Feed, void *, u32 *, List *, void *);
i32 AudioConverterSetProperty(void *, u32, u32, const void *);
i32 AudioConverterGetProperty(void *, u32, u32 *, void *);
i32 AudioFormatGetProperty(u32, u32, const void *, u32 *, void *);

static int bad;
static __thread int mine = 7;

#define CHECK(c, ...)                      \
    do {                                   \
        if (!(c)) {                        \
            bad++;                         \
            printf("line %d: ", __LINE__); \
            printf(__VA_ARGS__);           \
            printf("\n");                  \
        }                                  \
    } while (0)

#define A(s, sc) ((Addr){s, sc, 0})
#define PI 3.14159265358979

static double cpu(void) {
    struct ts t;
    clock_gettime(12, &t);
    return t.s * 1e3 + t.ns / 1e6;
}

static Fmt pcm(double rate, u32 ch, u32 bits, u32 flags) {
    u32 f = bits / 8 * (flags & 32 ? 1 : ch);
    return (Fmt){rate, 'lpcm', flags, f, 1, f, ch, bits, 0};
}

typedef struct {
    Fmt f;
    long at, end, piece;
    int i16s;
    float buf[8][4096];
} Src;

static i32 feed(void *c, u32 *n, List *l, void **d, void *ctx) {
    Src *s = ctx;
    long k = *n;
    if (k > s->piece)
        k = s->piece;
    if (k > s->end - s->at)
        k = s->end - s->at;
    int planar = s->f.flags & 32, ch = s->f.ch;
    for (long i = 0; i < k; i++)
        for (int c = 0; c < ch; c++) {
            double v = .5 * sin(2 * PI * 1000 * (s->at + i) / s->f.rate + c);
            if (planar)
                s->buf[c][i] = v;
            else if (s->i16s)
                ((i16 *)s->buf)[i * ch + c] = v * 32768;
            else
                ((float *)s->buf)[i * ch + c] = v;
        }
    for (int c = 0; c < (planar ? ch : 1); c++)
        l->b[c] =
            (Buf){planar ? 1 : ch, k * s->f.frame, planar ? (void *)s->buf[c] : (void *)s->buf};
    s->at += k;
    *n = k;
    return 0;
}

static float out[200000];
static Src src;

static void tone(double from, double to, u32 ci, u32 co, int i16s, int planar, long piece) {
    Fmt a = i16s ? pcm(from, ci, 16, 12) : pcm(from, ci, 32, planar ? 41 : 9),
        b = pcm(to, co, 32, 9);
    void *c = 0;
    i32 r = AudioConverterNew(&a, &b, &c);
    CHECK(r == 0 && c, "converter %d", r);
    if (!c)
        return;
    src.f = a;
    src.at = 0;
    src.end = from;
    src.piece = piece;
    src.i16s = i16s;
    long got = 0;
    for (;;) {
        u32 n = 480;
        List l = {1, {{co, 480 * b.frame, out + got * co}}};
        r = AudioConverterFillComplexBuffer(c, feed, &src, &n, &l, 0);
        CHECK(r == 0 && l.b[0].size == n * b.frame, "fill %d", r);
        got += n;
        if (n < 480 || got > 98000)
            break;
    }

    CHECK(got >= to - 2 && got <= to + 2, "%g -> %g gave %ld frames", from, to, got);
    double err = 0, sig = 0;
    for (long i = 200; i < got - 200; i++)
        for (u32 k = 0; k < co; k++) {
            double v = .5 * sin(2 * PI * 1000 * i / to + (ci == 1 ? 0 : k)),
                   d = out[i * co + k] - v;
            err += d * d;
            sig += v * v;
        }
    double snr = 10 * log10(sig / (err + 1e-30));
    printf("convert %g/%u%s -> %g/%u: %.0f dB\n", from, ci,
           i16s     ? " s16"
           : planar ? " planar"
                    : "",
           to, co, snr);
    CHECK(snr > (i16s ? 80 : 90), "too much noise");
    AudioConverterDispose(c);
}

typedef struct {
    long calls, frames;
    double phase;
    u64 last, most, prev;
    long gaps, late;
    double lead;
    int tls;
    double sample;
    void *id;
} Play;

static Play play;

static void note(Play *p, const Stamp *t, u32 n) {
    u64 now = AudioGetCurrentHostTime();
    p->tls = mine;
    if (p->calls && now - p->last > p->most)
        p->most = now - p->last;
    p->last = now;
    if (t->host < now)
        p->late++;
    p->lead += ((double)t->host - now) / 1e6;
    if (p->calls && t->sample != p->sample)
        p->gaps++;
    p->sample = t->sample + n;
    if (p->calls) {
        double d = (double)t->host - p->prev - n / 48e-6;
        if (d > 2e6 || d < -2e6)
            p->gaps++;
    }

    p->prev = t->host;
    p->calls++;
    p->frames += n;
}

static i32 render(void *ctx, u32 *flags, const Stamp *t, u32 bus, u32 n, List *l) {
    Play *p = ctx;
    note(p, t, n);
    float *o = l->b[0].p;
    for (u32 i = 0; i < n; i++) {
        p->phase += 2 * PI * 440 / 48000;
        o[2 * i] = o[2 * i + 1] = .2 * sin(p->phase);
    }
    return 0;
}

static i32 io(u32 dev, const Stamp *now, const List *in, const Stamp *it, List *o, const Stamp *t,
              void *ctx) {
    Play *p = ctx;
    note(p, t, o->b[0].size / 8);
    if (p->calls == 20) {
        AudioDeviceStop(dev, p->id);
        AudioDeviceDestroyIOProcID(dev, p->id);
    }
    return 0;
}

static void *unit;

static i32 record(void *ctx, u32 *flags, const Stamp *t, u32 bus, u32 n, List *none) {
    Play *p = ctx;
    static float b[8192];
    List l = {1, {{1, n * 4, b}}};
    if (AudioUnitRender(unit, flags, t, bus, n, &l) || l.b[0].size != n * 4)
        p->gaps += 1000;
    p->calls++;
    p->frames += n;
    p->tls = mine;
    p->lead += ((double)t->host - AudioGetCurrentHostTime()) / 1e6;
    return 0;
}

static void report(const char *what, Play *p, double ms, double used) {
    printf("%s: %ld calls of %ld frames in %.0f ms, longest wait %.1f ms, heard %.1f ms after the "
           "call, %ld late, %ld gaps, %.2f%% CPU\n",
           what, p->calls, p->calls ? p->frames / p->calls : 0, ms, p->most / 1e6,
           p->calls ? p->lead / p->calls : 0, p->late, p->gaps, used / ms * 100);
}

static i32 heard(u32 o, u32 n, const Addr *a, void *ctx) {
    u32 s = a->sel;
    printf("changed: object %u '%c%c%c%c'\n", o, s >> 24, s >> 16, s >> 8, s);
    ++*(int *)ctx;
    return 0;
}

int main(int argc, char **argv) {
    if (!getenv("YX_AUDIO") && !getenv("PIPEWIRE_RUNTIME_DIR")) {
        printf("set YX_AUDIO=null, this test would be heard\n");
        return 1;
    }
    int ms = argc > 1 ? atoi(argv[1]) : 1000;
    u64 t0 = AudioGetCurrentHostTime();
    CHECK(t0 && AudioConvertHostTimeToNanos(1000000) > 0, "host time");
    u32 dev = 0, n = 4;
    i32 r = AudioObjectGetPropertyData(1, &A('dOut', 'glob'), 0, 0, &n, &dev);
    printf("first question took %.1f ms\n", (AudioGetCurrentHostTime() - t0) / 1e6);
    CHECK(r == 0 && dev, "no output: %d", r);
    n = 0;
    r = AudioObjectGetPropertyDataSize(1, &A('dev#', 'glob'), 0, 0, &n);
    u32 ids[64];
    CHECK(r == 0 && n >= 4, "list");
    r = AudioObjectGetPropertyData(1, &A('dev#', 'glob'), 0, 0, &n, ids);
    for (u32 i = 0; i < n / 4; i++) {
        Text *name = 0, *uid = 0;
        u32 k = 8, tr = 0, st[4];
        char c[200] = "";
        AudioObjectGetPropertyData(ids[i], &A('lnam', 'glob'), 0, 0, &k, &name);
        k = 8;
        AudioObjectGetPropertyData(ids[i], &A('uid ', 'glob'), 0, 0, &k, &uid);
        k = 4;
        AudioObjectGetPropertyData(ids[i], &A('tran', 'glob'), 0, 0, &k, &tr);
        k = 200;
        AudioObjectGetPropertyData(ids[i], &A('name', 'outp'), 0, 0, &k, c);
        Fmt f = {0};
        k = 40;
        u32 so = 0, si = 0;
        AudioObjectGetPropertyDataSize(ids[i], &A('stm#', 'outp'), 0, 0, &so);
        AudioObjectGetPropertyDataSize(ids[i], &A('stm#', 'inpt'), 0, 0, &si);
        r = AudioObjectGetPropertyData(ids[i], &A('sfmt', so ? 'outp' : 'inpt'), 0, 0, &k, &f);
        CHECK(r == 0 && f.id == 'lpcm' && f.ch, "format of %u", ids[i]);
        printf("device %u%s: %s, %s, %u in %u out, %g Hz, %u channels, by %c%c%c%c\n", ids[i],
               ids[i] == dev ? "*" : "", name ? [name UTF8String] : "?", c, si / 4, so / 4, f.rate,
               f.ch, tr >> 24, tr >> 16, tr >> 8, tr);
        CHECK(name && uid && c[0], "names");
    }

    u32 v = 0;
    double rate = 0;
    n = 4;
    CHECK(!AudioObjectGetPropertyData(dev, &A('fsiz', 'outp'), 0, 0, &n, &v) && v, "buffer size");
    n = 8;
    CHECK(!AudioObjectGetPropertyData(dev, &A('nsrt', 'outp'), 0, 0, &n, &rate) && rate, "rate");
    printf("buffer %u frames, %g Hz\n", v, rate);
    CHECK(!AudioObjectHasProperty(dev, &A('ssrc', 'outp')) &&
              !AudioObjectHasProperty(dev, &A('volm', 'outp')) &&
              AudioObjectHasProperty(dev, &A('fsiz', 'outp')),
          "has property");
    CHECK(AudioObjectGetPropertyDataSize(9999, &A('uid ', 'glob'), 0, 0, &n) != 0,
          "device that does not exist");
    int changes = 0;
    CHECK(!AudioObjectAddPropertyListener(1, &A('dOut', 'glob'), heard, &changes) &&
              !AudioObjectAddPropertyListener(1, &A('dev#', 'glob'), heard, &changes),
          "listener");

    tone(44100, 48000, 2, 2, 0, 0, 512);
    tone(48000, 44100, 2, 2, 0, 1, 100);
    tone(48000, 16000, 1, 1, 0, 0, 480);
    tone(16000, 48000, 1, 2, 1, 0, 160);
    tone(48000, 48000, 2, 2, 0, 0, 77);
    tone(48000, 48000, 1, 2, 1, 0, 480);
    i16 s16[4] = {-32768, 32767, 1, -1}, back[4] = {0};
    {
        Fmt a = pcm(48000, 2, 16, 12), b = pcm(48000, 2, 32, 12);
        void *c, *d;
        i32 mid[4];
        r = AudioConverterNew(&a, &a, &c);
        (void)mid;
        (void)b;
        (void)d;
        CHECK(r == 0, "s16 converter");
        AudioConverterDispose(c);
    }

    Fmt aac = {48000, 'aac ', 0, 0, 1024, 0, 2, 0, 0}, f = pcm(48000, 2, 32, 9);
    void *no = (void *)1;
    r = AudioConverterNew(&aac, &f, &no);
    CHECK(r == 'fmt?' && !no, "AAC should be refused: %d", r);
    Fmt part = {48000, 'lpcm', 12, 0, 0, 0, 2, 16, 0};
    n = 40;
    r = AudioFormatGetProperty('fmti', 0, 0, &n, &part);
    CHECK(r == 0 && part.frame == 4 && part.packet == 4 && part.per_packet == 1, "format info");

    Desc d = {'auou', 'ahal', 'appl', 0, 0};
    void *comp = AudioComponentFindNext(0, &d), *u = 0;
    CHECK(comp && !AudioComponentFindNext(comp, &d), "component");
    r = AudioComponentInstanceNew(comp, &u);
    CHECK(r == 0 && u, "instance");
    u32 on = 1, off = 0;
    CHECK(!AudioUnitSetProperty(u, 2003, 2, 0, &on, 4) &&
              !AudioUnitSetProperty(u, 2003, 1, 1, &off, 4) &&
              !AudioUnitSetProperty(u, 2000, 0, 0, &dev, 4),
          "enable");
    Fmt hw;
    n = 40;
    CHECK(!AudioUnitGetProperty(u, 8, 2, 0, &hw, &n) && hw.rate == rate, "hardware format");
    CHECK(!AudioUnitSetProperty(u, 8, 1, 0, &f, 40), "format");
    Cb cb = {render, &play};
    CHECK(!AudioUnitSetProperty(u, 23, 1, 0, &cb, 16), "callback");
    CHECK(!AudioUnitInitialize(u), "initialize");
    for (int i = 0; i < 2; i++) {
        memset(&play, 0, sizeof play);
        double c = cpu();
        u64 a = mach_absolute_time();
        r = AudioOutputUnitStart(u);
        CHECK(r == 0, "start %d", r);
        usleep(ms * 1000);
        double used = cpu() - c, len = (mach_absolute_time() - a) / 1e6;
        AudioOutputUnitStop(u);
        long k = play.calls;
        usleep(50000);
        CHECK(k == play.calls, "called after stop");
        report(i ? "unit again" : "unit", &play, len, used);
        CHECK(k > len / 8 && play.tls == 7 && play.late <= k / 50, "playing");
    }

    AudioUnitUninitialize(u);
    AudioComponentInstanceDispose(u);

    u32 mic = 0;
    n = 4;
    AudioObjectGetPropertyData(1, &A('dIn ', 'glob'), 0, 0, &n, &mic);
    if (mic) {
        Fmt m = pcm(48000, 1, 32, 9);
        Cb in = {record, &play};
        memset(&play, 0, sizeof play);
        AudioComponentInstanceNew(comp, &unit);
        CHECK(!AudioUnitSetProperty(unit, 2003, 1, 1, &on, 4) &&
                  !AudioUnitSetProperty(unit, 2003, 2, 0, &off, 4) &&
                  !AudioUnitSetProperty(unit, 2000, 0, 0, &mic, 4) &&
                  !AudioUnitSetProperty(unit, 8, 2, 1, &m, 40) &&
                  !AudioUnitSetProperty(unit, 2005, 0, 0, &in, 16),
              "recording setup");
        CHECK(!AudioUnitInitialize(unit) && !AudioOutputUnitStart(unit), "recording start");
        usleep(500000);
        AudioComponentInstanceDispose(unit);
        report("microphone", &play, 500, 0);
        CHECK(play.calls > 50 && play.gaps == 0 && play.tls == 7, "recording");
    }

    u32 bytes = 480 * 8;
    CHECK(!AudioObjectSetPropertyData(dev, &A('bsiz', 'outp'), 0, 0, 4, &bytes), "set buffer size");
    memset(&play, 0, sizeof play);
    CHECK(!AudioDeviceCreateIOProcID(dev, io, &play, &play.id) && !AudioDeviceStart(dev, play.id),
          "device start");
    usleep(500000);
    printf("device: %ld calls of %ld frames\n", play.calls,
           play.frames / (play.calls ? play.calls : 1));
    CHECK(play.calls == 20 && play.frames == 9600, "device callback");
    CHECK(AudioDeviceStart(dev, play.id), "callback is gone");
    CHECK(!AudioObjectRemovePropertyListener(1, &A('dOut', 'glob'), heard, &changes), "listener");
    printf(bad ? "audio: %d wrong\n" : "audio ok\n", bad);
    return bad != 0;
}
