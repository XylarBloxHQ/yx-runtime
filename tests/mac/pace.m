#include "metal.h"

@interface NSEvent : NSObject
- (NSSize)locationInWindow;
@end

@interface NSWindow : NSObject
- (instancetype)initWithContentRect:(NSRect)r
                          styleMask:(NSUInteger)m
                            backing:(NSUInteger)b
                              defer:(BOOL)d;
- (void)makeKeyAndOrderFront:(id)s;
- (void)setContentView:(id)v;
- (void)setAcceptsMouseMovedEvents:(BOOL)y;
- (BOOL)makeFirstResponder:(id)r;
@end

@interface NSView : NSObject
- (instancetype)initWithFrame:(NSRect)r;
- (void)setWantsLayer:(BOOL)w;
- (void)setLayer:(id)l;
@end

@interface NSApplication : NSObject
+ (NSApplication *)sharedApplication;
- (BOOL)setActivationPolicy:(long)p;
- (void)run;
@end

@interface CAMetalLayer : NSObject
@property(retain) id<Dev> device;
@property NSUInteger pixelFormat;
@property BOOL displaySyncEnabled;
@property NSSize drawableSize;
- (id<Draw>)nextDrawable;
@end

@interface Later : NSObject
- (void)addScheduledHandler:(void (^)(id<Cmd>))b;
- (void)encodeSignalEvent:(id)e value:(uint64_t)v;
- (id)newSharedEvent;
- (BOOL)waitUntilSignaledValue:(uint64_t)v timeoutMS:(uint64_t)t;
@end

@interface Fill : NSObject
- (void)fillBuffer:(id<Buf>)b range:(NSRange)r value:(uint8_t)v;
@end

typedef id Queue_;

extern void dispatch_async(Queue_, void (^)(void));

extern struct {
    char c;
} _dispatch_main_q;

typedef id Sem;

Sem dispatch_semaphore_create(long) __attribute__((ns_returns_retained));
long dispatch_semaphore_wait(Sem, uint64_t);
long dispatch_semaphore_signal(Sem);

typedef struct {
    long sig;
    char space[56];
} Lock;

typedef struct {
    long sig;
    char space[40];
} Cond;

int pthread_mutex_lock(Lock *);
int pthread_mutex_unlock(Lock *);
int pthread_cond_wait(Cond *, Lock *);
int pthread_cond_signal(Cond *);
double fmin(double, double);

static Lock lock = {0x32AAABA7};
static Cond less = {0x3CB0B1BB};
static int away, line = 2, trouble, told;
static Later *ends;
static CAMetalLayer *layer;
static id<Tex> wide;
static id paint;
static id<Buf> quad, big;
static Sem next;
static double cpu, card, spread, end, per = 1;
static _Atomic int mouse;

static struct {
    int x;
    double from, to;
} P[200000];

static int made;
static unsigned seed = 7;

static void spin(double ms) {
    double e = CACurrentMediaTime() + ms / 1e3;
    while (CACurrentMediaTime() < e)
        ;
}

static void work(id<Cmd> b, int n) {
    if (!wide) {
        id<Blit> f = [b blitCommandEncoder];
        for (int i = 0; i < n; i++)
            [(Fill *)f fillBuffer:big range:(NSRange){0, 32 << 20} value:i];
        [f endEncoding];
        return;
    }

    id<Render> e = [b renderCommandEncoderWithDescriptor:pass(wide, 0, 0, 0, 1)];
    [e setRenderPipelineState:paint];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    Uni u = {{0, 0, 0, 0}, .5, 1};
    [e setVertexBytes:&u length:sizeof u atIndex:1];
    for (int i = 0; i < n; i++)
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e endEncoding];
}

static double timed(int n) {
    id<Cmd> b = [queue commandBuffer];
    work(b, n);
    double t = CACurrentMediaTime();
    [b commit];
    [b waitUntilCompleted];
    return (CACurrentMediaTime() - t) * 1e3;
}

static void picture(int k, double ms) {
    @autoreleasepool {
        spin(ms);
        id<Draw> d = [layer nextDrawable];
        if (!d) {
            trouble++;
            _exit(3);
        }
        id<Cmd> b = [queue commandBuffer];
        work(b, card * per);
        [[b renderCommandEncoderWithDescriptor:pass([d texture], .1, .1, k % 100 / 100., 1)]
            endEncoding];
        [(Later *)b addScheduledHandler:^(id<Cmd> x) { [d present]; }];
        [(Later *)b encodeSignalEvent:ends value:k + 1];
        [b addCompletedHandler:^(id<Cmd> x) {
            pthread_mutex_lock(&lock);
            told = k + 1;
            away--;
            pthread_cond_signal(&less);
            pthread_mutex_unlock(&lock);
        }];
        pthread_mutex_lock(&lock);
        away++;
        [b commit];
        {
            id<Cmd> e = [queue commandBuffer];
            [e addCompletedHandler:^(id<Cmd> x) {
                if (told <= k)
                    trouble++;
            }];
            [e commit];
        }
        while (away >= line)
            pthread_cond_wait(&less, &lock);
        pthread_mutex_unlock(&lock);
        dispatch_semaphore_signal(next);
    }
}

static void *watch(void *a) {
    for (int k = 0;; k++) {
        while (![ends waitUntilSignaledValue:k + 1 timeoutMS:1000]) {}
        P[k].to = CACurrentMediaTime();
    }
}

static void *scripts(void *a) {
    for (;;) {
        dispatch_semaphore_wait(next, ~0ull);
        double t = CACurrentMediaTime();
        if (t > end) {
            usleep(200000);
            for (int i = 0; i < made; i++)
                if (P[i].to)
                    printf("P %d %.6f %.6f\n", P[i].x, P[i].from, P[i].to);
            printf("trouble %d\n", trouble);
            fflush(0);
            _exit(0);
        }

        spin(.15);
        int k = made++;
        P[k].x = mouse;
        P[k].from = t;
        seed = seed * 1103515245 + 12345;
        double ms = cpu + spread * ((seed >> 16 & 1023) / 511.5 - 1);
        spin(ms / 2);
        dispatch_async((__bridge id)(void *)&_dispatch_main_q, ^{ picture(k, ms / 2); });
    }
}

static void chain(int k) {
    P[k].x = mouse;
    P[k].from = CACurrentMediaTime();
    made = k + 1;
    if (P[k].from < end)
        dispatch_async((__bridge id)(void *)&_dispatch_main_q, ^{ chain(k + 1); });
    usleep(25000);
    P[k].to = CACurrentMediaTime();
    if (P[k].from >= end) {
        for (int i = 0; i < made; i++)
            printf("P %d %.6f %.6f\n", P[i].x, P[i].from, P[i].to);
        fflush(0);
        _exit(0);
    }
}

@interface View : NSView
@end

@implementation View

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (void)mouseMoved:(NSEvent *)e {
    mouse = [e locationInWindow].w + .5;
}

@end

static double number(const char *p) {
    double r = 0, m = 0;
    for (; *p; p++)
        if (*p == '.')
            m = 1;
        else {
            r = r * 10 + *p - '0';
            m *= 10;
        }
    return m ? r / m : r;
}

int main(int n, char **a) {
    @autoreleasepool {
        double secs = n > 1 ? number(a[1]) : 2;
        cpu = n > 2 ? number(a[2]) : 3;
        card = n > 3 ? number(a[3]) : 10;
        spread = n > 4 ? number(a[4]) : 0;
        if (getenv("LINE"))
            line = atoi(getenv("LINE"));
        const char *kind = getenv("LOAD");
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:0];
        start();
        if (kind && *kind == 'c')
            big = [dev newBufferWithLength:32 << 20 options:32];
        else {
            wide = texture(80, 1920, 1080, 4, 2, NO);
            paint = pipe_(pdesc(@"fcolor", 80));
            static const Vtx Q[] = {{-1, 1, {90, 0, 0, 255}},
                                    {-1, -1, {0, 90, 0, 255}},
                                    {1, 1, {0, 0, 90, 255}},
                                    {1, -1, {90, 90, 0, 255}}};
            quad = [dev newBufferWithBytes:Q length:sizeof Q options:0];
        }

        timed(400);
        double few = 1e9, many = 1e9;
        for (int i = 0; i < 5; i++) {
            few = fmin(few, timed(100));
            many = fmin(many, timed(500));
        }
        per = 400 / (many - few);
        if (!(per > 0) || per > 1e4)
            per = 1e4;
        printf("C %.1f\n", per);
        NSWindow *w = [[NSWindow alloc] initWithContentRect:(NSRect){0, 0, 1920, 1080}
                                                  styleMask:15
                                                    backing:2
                                                      defer:NO];
        NSView *c = [[View alloc] initWithFrame:(NSRect){0, 0, 1920, 1080}];
        layer = [CAMetalLayer new];
        layer.device = dev;
        layer.pixelFormat = 80;
        layer.displaySyncEnabled = NO;
        layer.drawableSize = (NSSize){640, 360};
        [c setLayer:layer];
        [c setWantsLayer:YES];
        [w setContentView:c];
        [w setAcceptsMouseMovedEvents:YES];
        [w makeFirstResponder:c];
        [w makeKeyAndOrderFront:nil];
        end = CACurrentMediaTime() + secs;
        next = dispatch_semaphore_create(1);
        if (getenv("ORDER")) {
            dispatch_async((__bridge id)(void *)&_dispatch_main_q, ^{ chain(0); });
            [app run];
        }
        ends = [(Later *)dev newSharedEvent];
        pthread_t t;
        pthread_create(&t, 0, watch, 0);
        pthread_create(&t, 0, scripts, 0);
        [app run];
    }

    return 0;
}
