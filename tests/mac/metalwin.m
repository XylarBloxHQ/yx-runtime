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

int sprintf(char *, const char *, ...);

static id slow_pipeline(int number) {
    static char text[400000];
    char *to = text;
    int new_today = (int)(CACurrentMediaTime() * 1000) % 1000003;
    to += sprintf(to, "#include <metal_stdlib>\nusing namespace metal;\n"
                      "struct Corner { float4 at [[position]]; float2 on; };\n"
                      "vertex Corner corner(uint i [[vertex_id]]) {\n"
                      "    float2 p = float2(i & 1, i >> 1) * 2 - 1;\n"
                      "    Corner c;\n    c.at = float4(p, 0.5, 1);\n    c.on = p;\n    return c;\n"
                      "}\n"
                      "fragment float4 slow(Corner c [[stage_in]]) {\n"
                      "    float4 v = float4(c.on, c.on.yx);\n");
    for (int i = 0; i < 900; i++)
        to += sprintf(to, "    v = sin(v.yzwx * %d.25 + cos(v * %d.5)) + v * 0.5;\n",
                      i + number * 7919, i * 3 + new_today);
    sprintf(to, "    return float4(0, 1, 0, 1) + min(abs(v), 0.001) * 0.001;\n}\n");
    NSError *e = nil;
    id<Lib> own = [dev newLibraryWithSource:[NSString stringWithUTF8String:text] options:nil error:&e];
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [own newFunctionWithName:@"corner"];
    d.fragmentFunction = [own newFunctionWithName:@"slow"];
    d.colorAttachments[0].pixelFormat = 80;
    d.depthAttachmentPixelFormat = 252;
    return pipe_(d);
}

static double milliseconds_to_draw(id pipeline, id<Draw> d, id<Tex> onto, id<Tex> depth, int *green) {
    id<Buf> middle = [dev newBufferWithLength:256 options:0];
    double start = CACurrentMediaTime();
    id<Cmd> c = [queue commandBuffer];
    MTLRenderPassDescriptor *p = pass(onto, 1, 0, 0, 1);
    p.depthAttachment.texture = depth;
    p.depthAttachment.loadAction = 2;
    p.depthAttachment.clearDepth = 1;
    id<Render> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:pipeline];
    [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e endEncoding];
    id<Blit> b = [c blitCommandEncoder];
    [b copyFromTexture:onto
                     sourceSlice:0
                     sourceLevel:0
                    sourceOrigin:(MOrigin) { [onto width] / 2, [onto height] / 2, 0 }
                      sourceSize:(MSize) { 1, 1, 1 }
                        toBuffer:middle
               destinationOffset:0
          destinationBytesPerRow:256
        destinationBytesPerImage:256
                         options:0];
    [b endEncoding];
    if (d)
        [c presentDrawable:d];
    [c commit];
    [c waitUntilCompleted];
    const uint8_t *color = [middle contents];
    *green = color[1] > 250 && color[2] < 5;
    return (CACurrentMediaTime() - start) * 1e3;
}

static void late_shaders(void) {
    layer.framebufferOnly = NO;
    layer.displaySyncEnabled = NO;
    layer.drawableSize = (NSSize){640, 480};
    int green = 0;
    id<Tex> small = texture(80, 320, 200, 5, 2, NO), small_depth = texture(252, 320, 200, 4, 2, NO);
    double whole = milliseconds_to_draw(slow_pipeline(1), nil, small, small_depth, &green);
    printf("a slow shader for a picture of its own: %.0f ms\n", whole);
    OK(green);
    id<Tex> depth = texture(252, 640, 480, 4, 2, NO);
    double start = CACurrentMediaTime(), first = 0, longest = 0;
    id pipeline = slow_pipeline(2);
    double made = CACurrentMediaTime() - start;
    int pictures = 0;
    for (green = 0; !green && CACurrentMediaTime() < start + 10; pictures++)
        @autoreleasepool {
            pump();
            id<Draw> d = [layer nextDrawable];
            double time = milliseconds_to_draw(pipeline, d, [d texture], depth, &green);
            first = first ? first : time;
            longest = longest > time ? longest : time;
        }
    printf("the same in the scene: made in %.0f ms, first picture after %.1f ms, longest %.1f ms, "
           "there after %d pictures and %.0f ms\n",
           made * 1e3, first, longest, pictures, (CACurrentMediaTime() - start) * 1e3);
    OK(green);
    OK(pictures > 3 && longest < whole / 2);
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
        late_shaders();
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
