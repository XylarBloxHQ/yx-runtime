#include "metal.h"

@interface NSWindow : NSObject
- (instancetype)initWithContentRect:(NSRect)r
                          styleMask:(NSUInteger)m
                            backing:(NSUInteger)b
                              defer:(BOOL)d;
- (void)makeKeyAndOrderFront:(id)s;
- (void)setContentView:(id)v;
- (void)setContentSize:(NSSize)s;
- (CGFloat)backingScaleFactor;
- (void)close;
@end

@interface NSView : NSObject
- (instancetype)initWithFrame:(NSRect)r;
- (void)setWantsLayer:(BOOL)w;
- (void)setLayer:(id)l;
- (NSRect)bounds;
@end

@interface NSApplication : NSObject
+ (NSApplication *)sharedApplication;
- (id)nextEventMatchingMask:(NSUInteger)m untilDate:(id)d inMode:(NSString *)s dequeue:(BOOL)q;
- (void)sendEvent:(id)e;
- (void)finishLaunching;
- (BOOL)setActivationPolicy:(long)p;
@end

@interface CAMetalLayer : NSObject
@property(retain) id<Dev> device;
@property NSUInteger pixelFormat, maximumDrawableCount;
@property BOOL framebufferOnly, displaySyncEnabled;
@property NSSize drawableSize;
- (id<Draw>)nextDrawable;
@end

extern NSString *const NSDefaultRunLoopMode;
static NSApplication *app;
static CAMetalLayer *layer;
static id pt, pq, smp;
static id<Tex> pic;
static id<Buf> vb;
static _Atomic int shown;
static _Atomic int unshown;
static const Vtx V[] = {{0, .8, {255, 0, 0, 255}},
                        {-.8, -.8, {0, 255, 0, 255}},
                        {.8, -.8, {0, 0, 255, 255}},
                        {-1, 1, {0}},
                        {-1, -1, {0}},
                        {1, 1, {0}},
                        {1, -1, {0}}};

static void pump(void) {
    id e;
    while ((e = [app nextEventMatchingMask:~0ul
                                 untilDate:nil
                                    inMode:NSDefaultRunLoopMode
                                   dequeue:YES]))
        [app sendEvent:e];
}

static int frame(int handler) {
    id<Draw> d = [layer nextDrawable];
    if (!d)
        return 0;
    id<Cmd> c = [queue commandBuffer];
    id<Render> e = [c renderCommandEncoderWithDescriptor:pass([d texture], .1, .1, .2, 1)];
    [e setVertexBuffer:vb offset:0 atIndex:16];
    Uni u = {{-.5, 0, 0, 0}, .5, .45};
    [e setRenderPipelineState:pt];
    [e setVertexBytes:&u length:sizeof u atIndex:1];
    [e drawPrimitives:3 vertexStart:0 vertexCount:3];
    u.move[0] = .5;
    [e setRenderPipelineState:pq];
    [e setVertexBytes:&u length:sizeof u atIndex:1];
    [e setFragmentTexture:pic atIndex:0];
    [e setFragmentSamplerState:smp atIndex:0];
    [e drawPrimitives:4 vertexStart:3 vertexCount:4];
    [e endEncoding];
    if (handler)
        [d addPresentedHandler:^(id<Draw> x) {
            if ([x presentedTime] > 0)
                shown++;
            else
                unshown++;
        }];
    [c presentDrawable:d];
    [c commit];
    return 1;
}

static double run(double secs, int handler) {
    int n = 0;
    double t = CACurrentMediaTime(), e = t + secs;
    while (CACurrentMediaTime() < e)
        @autoreleasepool {
            pump();
            n += frame(handler);
        }
    return n / (CACurrentMediaTime() - t);
}

int main(void) {
    @autoreleasepool {
        app = [NSApplication sharedApplication];
        [app setActivationPolicy:0];
        [app finishLaunching];
        start();
        NSWindow *w = [[NSWindow alloc] initWithContentRect:(NSRect){100, 100, 640, 480}
                                                  styleMask:15
                                                    backing:2
                                                      defer:NO];
        NSView *v = [[NSView alloc] initWithFrame:(NSRect){0, 0, 640, 480}];
        layer = [CAMetalLayer new];
        layer.device = dev;
        OK(layer.pixelFormat == 80 && layer.framebufferOnly && layer.displaySyncEnabled &&
           layer.maximumDrawableCount == 3);
        layer.drawableSize = (NSSize){640, 480};
        [v setLayer:layer];
        [v setWantsLayer:YES];
        [w setContentView:v];
        [w makeKeyAndOrderFront:nil];
        pt = pipe_(pdesc(@"fcolor", 80));
        pq = pipe_(pdesc(@"ftex", 80));
        smp = [dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]];
        vb = [dev newBufferWithBytes:V length:sizeof V options:0];
        uint8_t four[] = {255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255};
        pic = texture(70, 2, 2, 1, 1, NO);
        [pic replaceRegion:(MRegion) { {0, 0, 0}, {2, 2, 1} }
               mipmapLevel:0
                     slice:0
                 withBytes:four
               bytesPerRow:8
             bytesPerImage:16];
        for (int i = 0; i < 500 && !frame(0); i++) {
            pump();
            usleep(5000);
        }
        double f = run(1, 1);
        usleep(100000);
        printf("synchronised: %.0f pictures a second, %d shown, %d not\n", f, shown, unshown);
        OK(shown > 20);
        if (getenv("SHOT")) {
            char s[300];
            snprintf(s, 300, "grim %s-1.png", getenv("SHOT"));
            system(s);
        }

        layer.displaySyncEnabled = NO;
        printf("free: %.0f pictures a second\n", run(1, 0));
        {
            const char *go = getenv("GO");
            char s[300];
            snprintf(s, 300, "%s 2 > /dev/null", go);
            OK(!system(s));
            double away = 1e9;
            for (int i = 0; i < 8 && away > 40; i++)
                away = run(.5, 0);
            snprintf(s, 300, "%s 1 > /dev/null", go);
            OK(!system(s));
            run(.3, 0);
            double back = run(.3, 0);
            printf("out of sight: %.0f, back: %.0f\n", away, back);
            BOOL x11 = getenv("DISPLAY") != 0;
            OK((x11 || away > 20 && away < 40) && back > 300);
        }

        layer.maximumDrawableCount = 2;
        printf("two pictures: %.0f a second\n", run(.5, 0));
        layer.maximumDrawableCount = 3;
        int none = 0;
        for (int i = 0; i < 60; i++)
            @autoreleasepool {
                NSUInteger s = 300 + i * 11;
                [w setContentSize:(NSSize){s, s * 3 / 4}];
                layer.drawableSize = (NSSize){s, s * 3 / 4};
                pump();
                for (int k = 0; k < 3; k++)
                    none += !frame(0);
            }
        printf("60 sizes, %d times no picture\n", none);
        OK(none < 3);
        run(.2, 0);
        if (getenv("SHOT")) {
            char s[300];
            snprintf(s, 300, "grim %s-2.png", getenv("SHOT"));
            system(s);
        }

        @autoreleasepool {
            int got = 0;
            double t = CACurrentMediaTime();
            id keep[4];
            for (int i = 0; i < 4; i++)
                got += !!(keep[i] = [layer nextDrawable]);
            t = CACurrentMediaTime() - t;
            OK(got == 3 && t > .9 && t < 1.6);
        }

        OK(frame(0));
        [w close];
        pump();
        @autoreleasepool {
            frame(0);
        }
        usleep(50000);
    }

    printf(bad ? "metalwin: %d problems\n" : "metalwin ok\n", bad);
    _exit(bad ? 1 : 0);
}
