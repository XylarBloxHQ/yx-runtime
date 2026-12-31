#include "gl.h"

typedef struct {
    double w, h;
} Size2;

int usleep(unsigned);
int system(const char *);

extern id NSApp;

@interface NSApplication : NSObject
+ (id)sharedApplication;
- (void)setActivationPolicy:(long)p;
- (void)finishLaunching;
- (id)nextEventMatchingMask:(unsigned long long)m
                  untilDate:(id)d
                     inMode:(id)x
                    dequeue:(signed char)q;
- (void)sendEvent:(id)e;
@end

@interface NSView : NSObject
- (id)initWithFrame:(Rect4)r;
- (Rect4)bounds;
- (void)setWantsBestResolutionOpenGLSurface:(signed char)b;
- (void)setWantsLayer:(signed char)b;
@end

@interface NSWindow : NSObject
- (id)initWithContentRect:(Rect4)r
                styleMask:(unsigned long)m
                  backing:(unsigned long)b
                    defer:(signed char)d;
- (void)setContentView:(NSView *)v;
- (void)makeKeyAndOrderFront:(id)s;
- (void)setContentSize:(Size2)s;
- (void)orderOut:(id)s;
@end

@interface NSString : NSObject
@end

static void events(void) {
    id e;
    while ((e = [NSApp nextEventMatchingMask:~0ull
                                   untilDate:0
                                      inMode:@"kCFRunLoopDefaultMode"
                                     dequeue:1]))
        [NSApp sendEvent:e];
}

static NSOpenGLContext *cx;

static unsigned long long now(void) {
    return mach_absolute_time();
}

static void draw(int w, int h, float t) {
    glViewport(0, 0, w, h);
    glEnable(0xC11);
    glScissor(0, 0, w / 2, h);
    glClearColor(1, 0, 0, 1);
    glClear(0x4000);
    glScissor(w / 2, 0, w - w / 2, h);
    glClearColor(0, 1, 0, 1);
    glClear(0x4000);
    glScissor(w / 2 - 50, h / 2 - 50, 100, 100);
    glClearColor(t, 0, 1, 1);
    glClear(0x4000);
}

static double run(int n, int w, int h, unsigned long long *most) {
    unsigned long long a = now(), l = a;
    *most = 0;
    for (int i = 0; i < n; i++) {
        events();
        draw(w, h, 0);
        [cx flushBuffer];
        unsigned long long t = now();
        if (i > 5 && t - l > *most)
            *most = t - l;
        l = t;
    }

    return n / ((now() - a) / 1e9);
}

int main(void) {
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:0];
    [NSApp finishLaunching];
    NSWindow *win = [[NSWindow alloc] initWithContentRect:(Rect4){100, 100, 640, 480}
                                                styleMask:15
                                                  backing:2
                                                    defer:0];
    NSView *v = [[NSView alloc] initWithFrame:(Rect4){0, 0, 640, 480}];
    [win setContentView:v];
    unsigned a[] = {73, 5, 8, 24, 11, 8, 12, 24, 99, 0x4100, 0};
    NSOpenGLPixelFormat *f = [[NSOpenGLPixelFormat alloc] initWithAttributes:a];
    cx = [[NSOpenGLContext alloc] initWithFormat:f shareContext:0];
    [cx makeCurrentContext];
    [cx setView:v];
    [win makeKeyAndOrderFront:0];
    for (int i = 0; i < 20; i++) {
        events();
        usleep(10000);
    }
    [cx update];
    printf("%s, %s\n", glGetString(0x1F02), glGetString(0x1F01));
    int on = 1, off = 0;
    unsigned long long most;
    [cx setValues:&on forParameter:222];
    run(30, 640, 480, &most);
    double fps = run(300, 640, 480, &most);
    printf("in step with the screen: %.1f pictures per second, longest %.1f ms\n", fps, most / 1e6);
    if (system("grim -t ppm one.ppm"))
        printf("no picture\n");
    [cx setValues:&off forParameter:222];
    fps = run(3000, 640, 480, &most);
    unsigned long long t0 = now();
    for (int i = 0; i < 3000; i++)
        events();
    unsigned long long t1 = now();
    for (int i = 0; i < 3000; i++) {
        glClear(0x4000);
        [cx flushBuffer];
    }
    printf("as fast as possible: %.0f pictures per second; asking for events %.1f us, clear and "
           "flush %.1f us\n",
           fps, (t1 - t0) / 3e6, (now() - t1) / 3e6);
    [win setContentSize:(Size2){800, 600}];
    for (int i = 0; i < 20; i++) {
        events();
        usleep(10000);
    }
    [cx update];
    [cx setValues:&on forParameter:222];
    Rect4 b = [v bounds];
    int vp[4];
    draw(b.w, b.h, 0);
    [cx flushBuffer];
    run(20, b.w, b.h, &most);
    glGetIntegerv(0xBA2, vp);
    printf("after a new size: %g x %g\n", b.w, b.h);
    if (system("grim -t ppm two.ppm"))
        printf("no picture\n");
    unsigned long long t = now();
    [win orderOut:0];
    run(20, 800, 600, &most);
    printf("hidden: 20 pictures in %.0f ms\n", (now() - t) / 1e6);
    [win makeKeyAndOrderFront:0];
    for (int i = 0; i < 20; i++) {
        events();
        usleep(10000);
    }
    [cx update];
    run(20, 800, 600, &most);
    if (system("grim -t ppm three.ppm"))
        printf("no picture\n");
    printf("GL error %x\n", glGetError());
    return 0;
}
