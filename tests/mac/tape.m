#include "metal.h"

@interface NSWindow : NSObject
- (instancetype)initWithContentRect:(NSRect)r
                          styleMask:(NSUInteger)m
                            backing:(NSUInteger)b
                              defer:(BOOL)d;
- (void)setReleasedWhenClosed:(BOOL)yes;
- (void)makeKeyAndOrderFront:(id)s;
- (void)setContentView:(id)v;
- (void)setContentSize:(NSSize)s;
- (void)close;
@end

@interface NSView : NSObject
- (instancetype)initWithFrame:(NSRect)r;
- (void)setWantsLayer:(BOOL)w;
- (void)setLayer:(id)l;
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
@property NSUInteger pixelFormat;
@property BOOL displaySyncEnabled;
@property NSSize drawableSize;
- (id<Draw>)nextDrawable;
@end

extern NSString *const NSDefaultRunLoopMode;

#define CELLS 16
#define DOTS 4
#define SIDE (CELLS * DOTS)
#define PAINTERS 4
#define MOST_AT_ONCE 6
#define LINKS 40

static const char TEXT[] =
    "#include <metal_stdlib>\n"
    "using namespace metal;\n"
    "struct Corner { float4 at [[position]]; };\n"
    "vertex Corner cell(uint i [[vertex_id]], constant float4 &place [[buffer(1)]]) {\n"
    "    Corner c;\n"
    "    c.at = float4(place.xy + place.zw * float2(i & 1, i >> 1), 0.5, 1);\n"
    "    return c;\n"
    "}\n"
    "fragment float4 plain(constant float4 &color [[buffer(0)]]) {\n"
    "    return color;\n"
    "}\n"
    "fragment float4 looked(texture2d<float> picture [[texture(0)]],\n"
    "                       constant float4 &more [[buffer(0)]]) {\n"
    "    return picture.read(uint2(0, 0)) + more;\n"
    "}\n"
    "kernel void fill(device uint *out [[buffer(0)]], constant uint &value [[buffer(1)]],\n"
    "                 uint i [[thread_position_in_grid]]) {\n"
    "    out[i] = value;\n"
    "}\n"
    "kernel void step(texture2d<float> from [[texture(0)]],\n"
    "                 texture2d<float, access::write> to [[texture(1)]],\n"
    "                 uint2 at [[thread_position_in_grid]]) {\n"
    "    to.write(from.read(at) + float4(1.0 / 255.0, 0, 0, 0), at);\n"
    "}\n";

typedef struct {
    float x, y, w, h;
} Place;

typedef struct {
    float r, g, b, a;
} Color;

static id<Lib> source;
static id plain, looked, fill, step;
static _Atomic int waiting, wrong, checked, dropped, stop, chained;
static double end;
static int blind;

static uint32_t next(uint32_t *seed) {
    *seed = *seed * 1664525 + 1013904223;
    return *seed >> 8;
}

static Color color_of(uint32_t seed, int cell) {
    uint32_t mix = (seed * 31 + cell) * 2654435761u;
    return (Color){(mix >> 24) / 255.f, (mix >> 16 & 255) / 255.f, (mix >> 8 & 255) / 255.f, 1};
}

static uint32_t bytes_of(Color c) {
    uint32_t r = c.r * 255 + .5f, g = c.g * 255 + .5f, b = c.b * 255 + .5f, a = c.a * 255 + .5f;
    return r | g << 8 | b << 16 | a << 24;
}

static MTLRenderPipelineDescriptor *about(NSString *fragment) {
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [source newFunctionWithName:@"cell"];
    d.fragmentFunction = [source newFunctionWithName:fragment];
    d.colorAttachments[0].pixelFormat = 70;
    return d;
}

static id fresh_pipeline(NSString *fragment, uint32_t number) {
    MTLRenderPipelineDescriptor *d = about(fragment);
    static const uint8_t factors[] = {0, 2, 3, 4, 5, 6, 7, 8, 9, 10};
    d.colorAttachments[0].blendingEnabled = YES;
    d.colorAttachments[0].sourceRGBBlendFactor = 1;
    d.colorAttachments[0].destinationRGBBlendFactor = 0;
    d.colorAttachments[0].sourceAlphaBlendFactor = 1;
    d.colorAttachments[0].destinationAlphaBlendFactor = factors[number % 10];
    d.colorAttachments[0].rgbBlendOperation = 0;
    d.colorAttachments[0].writeMask = 15;
    return pipe_(d);
}

static id<Tex> small(Color c) {
    uint32_t dots[16];
    for (int i = 0; i < 16; i++)
        dots[i] = bytes_of(c);
    id<Tex> t = texture(70, 4, 4, 1, 0, NO);
    [t replaceRegion:(MRegion) { {0, 0, 0}, {4, 4, 1} }
          mipmapLevel:0
                slice:0
            withBytes:dots
          bytesPerRow:16
        bytesPerImage:64];
    return t;
}

typedef struct {
    uint32_t seed;
    __unsafe_unretained id<Render> e;
    __unsafe_unretained id<Buf> late;
    int from, to;
    int alone;
} Share;

static void cells(Share *share) {
    id<Render> e = share->e;
    for (int cell = share->from; cell < share->to; cell++) {
        Color c = color_of(share->seed, cell), none = {0, 0, 0, 0};
        Place place = {cell % CELLS * 2.f / CELLS - 1, 1 - (cell / CELLS + 1) * 2.f / CELLS,
                       2.f / CELLS, 2.f / CELLS};
        int kind = (share->seed + cell) % 5;
        if (share->alone && cell % 53 == 7)
            [e setRenderPipelineState:fresh_pipeline(kind == 2 ? @"looked" : @"plain",
                                                     share->seed + cell)];
        else
            [e setRenderPipelineState:kind == 2 ? looked : plain];
        if (kind == 4) {
            id<Buf> own = [dev newBufferWithBytes:&place length:sizeof place options:0];
            [e setVertexBuffer:own offset:0 atIndex:1];
        } else
            [e setVertexBytes:&place length:sizeof place atIndex:1];
        if (kind == 0)
            [e setFragmentBytes:&c length:sizeof c atIndex:0];
        else if (kind == 1) {
            id<Buf> own = [dev newBufferWithLength:256 + sizeof c options:0];
            [e setFragmentBuffer:own offset:256 atIndex:0];
            memcpy((char *)[own contents] + 256, &c, sizeof c);
        } else if (kind == 2) {
            [e setFragmentTexture:small(c) atIndex:0];
            [e setFragmentBytes:&none length:sizeof none atIndex:0];
        } else if (kind == 3) {
            [e setFragmentBuffer:share->late offset:cell * 256 atIndex:0];
        } else {
            Color many[60];
            for (int i = 0; i < 60; i++)
                many[i] = c;
            [e setFragmentBytes:many length:sizeof(Color) * (1 + cell % 60) atIndex:0];
        }
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    }
    [e endEncoding];
}

static void *cells_there(void *share) {
    @autoreleasepool {
        cells(share);
    }
    return 0;
}

static void look_at(id<Buf> back, uint32_t seed) {
    if (blind) {
        checked++;
        return;
    }
    const uint32_t *dots = [back contents];
    int off = 0;
    for (int cell = 0; cell < CELLS * CELLS; cell++) {
        uint32_t wanted = bytes_of(color_of(seed, cell));
        for (int k = 0; k < DOTS * DOTS; k++) {
            uint32_t dot = dots[(cell / CELLS * DOTS + k / DOTS) * SIDE + cell % CELLS * DOTS + k % DOTS];
            for (int part = 0; part < 32; part += 8) {
                int d = (int)(dot >> part & 255) - (int)(wanted >> part & 255);
                if (d > 1 || d < -1) {
                    if (!off++ && wrong < 10)
                        printf("  picture %u, cell %d (kind %d): %08x, not %08x\n", seed, cell,
                               (seed + cell) % 5, dot, wanted);
                    break;
                }
            }
        }
    }
    wrong += off > 0;
    checked++;
}

static void copy_out(id<Cmd> c, id<Tex> from, id<Buf> to) {
    id<Blit> b = [c blitCommandEncoder];
    [b copyFromTexture:from
                     sourceSlice:0
                     sourceLevel:0
                    sourceOrigin:(MOrigin){0, 0, 0}
                      sourceSize:(MSize){SIDE, SIDE, 1}
                        toBuffer:to
               destinationOffset:0
          destinationBytesPerRow:SIDE * 4
        destinationBytesPerImage:SIDE * SIDE * 4
                         options:0];
    [b endEncoding];
}

static id<Cmd> picture(id<Queue> from, uint32_t seed) {
    id<Cmd> c = [from commandBuffer];
    id<Tex> onto = texture(70, SIDE, SIDE, 5, 2, NO);
    id<Buf> late = [dev newBufferWithLength:CELLS * CELLS * 256 options:0];
    id<Buf> back = [dev newBufferWithLength:SIDE * SIDE * 4 options:0];
    MTLRenderPassDescriptor *p = pass(onto, 0, 0, 0, 0);
    if (seed % 5 == 3) {
        id<Many> many = [c parallelRenderCommandEncoderWithDescriptor:p];
        id<Render> parts[3];
        Share shares[3];
        pthread_t threads[3];
        for (int i = 0; i < 3; i++) {
            parts[i] = [many renderCommandEncoder];
            shares[i] = (Share){seed, parts[i], late, CELLS * CELLS * i / 3,
                                CELLS * CELLS * (i + 1) / 3, 0};
        }
        for (int i = 0; i < 3; i++)
            pthread_create(&threads[i], 0, cells_there, &shares[i]);
        for (int i = 0; i < 3; i++)
            pthread_join(threads[i], 0);
        [many endEncoding];
    } else {
        id<Render> e = [c renderCommandEncoderWithDescriptor:p];
        Share share = {seed, e, late, 0, CELLS * CELLS, 1};
        cells(&share);
    }
    copy_out(c, onto, back);
    for (int cell = 0; cell < CELLS * CELLS; cell++) {
        Color color = color_of(seed, cell);
        memcpy((char *)[late contents] + cell * 256, &color, sizeof color);
    }
    [c addCompletedHandler:^(id<Cmd> done) {
        if ([done status] != 4)
            wrong++;
        look_at(back, seed);
        waiting--;
    }];
    return c;
}

static void *painter(void *number) {
    uint32_t seed = 7919 * (1 + (uint32_t)(long)number);
    id<Queue> own = (long)number & 1 ? [dev newCommandQueue] : queue;
    while (!stop && CACurrentMediaTime() < end)
        @autoreleasepool {
            id<Cmd> c = picture(own, next(&seed));
            if (seed % 7 == 0) {
                dropped++;
                continue;
            }
            waiting++;
            [c commit];
            if (seed % 11 == 0)
                [c waitUntilCompleted];
            while (waiting > MOST_AT_ONCE && !stop)
                usleep(200);
        }
    return 0;
}

static void *noise(void *unused) {
    uint32_t seed = 5;
    while (!stop && CACurrentMediaTime() < end)
        @autoreleasepool {
            id<Tex> t = texture(70, 1 + next(&seed) % 300, 1 + next(&seed) % 300, 1 + next(&seed) % 2 * 4,
                                2, next(&seed) & 1);
            id<Tex> view = [t newTextureViewWithPixelFormat:70
                                                textureType:2
                                                     levels:(NSRange){0, 1}
                                                     slices:(NSRange){0, 1}];
            id<Buf> b = [dev newBufferWithLength:1 + next(&seed) % 100000 options:0];
            memset([b contents], 0xee, [b length]);
            usleep(next(&seed) % 300);
        }
    return 0;
}

static void link(id<Cmd> c, id<Tex> from, id<Tex> to, int number) {
    if (number % 4 == 3) {
        id<Comp> k = [c computeCommandEncoder];
        [k setComputePipelineState:step];
        [k setTexture:from atIndex:0];
        [k setTexture:to atIndex:1];
        [k dispatchThreadgroups:(MSize){SIDE / 8, SIDE / 8, 1}
            threadsPerThreadgroup:(MSize){8, 8, 1}];
        [k endEncoding];
        return;
    }
    Color more = {1 / 255.f, 0, 0, 0};
    Place all = {-1, -1, 2, 2};
    id<Render> e = [c renderCommandEncoderWithDescriptor:pass(to, 0, 0, 1, 1)];
    [e setRenderPipelineState:looked];
    [e setVertexBytes:&all length:sizeof all atIndex:1];
    [e setFragmentTexture:from atIndex:0];
    [e setFragmentBytes:&more length:sizeof more atIndex:0];
    for (int i = 0; i < (number % 3 ? 1 : 70); i++)
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e endEncoding];
}

static void through(id<Blit> b, id<Tex> from, id<Tex> to) {
    [b copyFromTexture:from
              sourceSlice:0
              sourceLevel:0
             sourceOrigin:(MOrigin){0, 0, 0}
               sourceSize:(MSize){SIDE, SIDE, 1}
                toTexture:to
         destinationSlice:0
         destinationLevel:0
        destinationOrigin:(MOrigin){0, 0, 0}];
}

static void chain(NSUInteger usage) {
    id<Tex> a = texture(70, SIDE, SIDE, usage, 2, NO), b = texture(70, SIDE, SIDE, usage, 2, NO);
    id<Buf> back = [dev newBufferWithLength:SIDE * SIDE * 4 options:0];
    id<Cmd> c = [queue commandBuffer];
    [[c renderCommandEncoderWithDescriptor:pass(a, 0, 0, 0, 1)] endEncoding];
    int steps = 0;
    for (int number = 0; number < LINKS; number++) {
        if (number % 5 == 4) {
            id<Blit> x = [c blitCommandEncoder];
            through(x, a, b);
            [x endEncoding];
        } else {
            link(c, a, b, usage & 2 ? number : number % 3);
            steps++;
        }
        id<Tex> t = a;
        a = b;
        b = t;
        if (number % 3 == 1) {
            [c commit];
            c = [queue commandBuffer];
        }
    }
    copy_out(c, a, back);
    [c commit];
    [c waitUntilCompleted];
    const uint32_t *dots = [back contents];
    int off = 0;
    for (int i = 0; i < SIDE * SIDE; i++)
        off += dots[i] != (0xff000000 | steps);
    if (off && !blind) {
        printf("  a chain of %d steps (usage %lu): %d wrong, first %08x\n", steps, usage, off, dots[0]);
        wrong++;
    }
    chained++;
}

static void *wait_for(void *command) {
    @autoreleasepool {
        id<Cmd> c = (__bridge id<Cmd>)command;
        [c waitUntilCompleted];
        if ([c status] != 4)
            wrong++;
    }
    return 0;
}

static void many_wait(uint32_t seed) {
    id<Cmd> c = picture(queue, seed);
    waiting++;
    pthread_t threads[4];
    for (int i = 0; i < 2; i++)
        pthread_create(&threads[i], 0, wait_for, (__bridge void *)c);
    [c commit];
    for (int i = 2; i < 4; i++)
        pthread_create(&threads[i], 0, wait_for, (__bridge void *)c);
    for (int i = 0; i < 4; i++)
        pthread_join(threads[i], 0);
}

static void filled(id<Cmd> c, id<Buf> b, uint32_t value) {
    id<Comp> k = [c computeCommandEncoder];
    [k setComputePipelineState:fill];
    [k setBuffer:b offset:0 atIndex:0];
    [k setBytes:&value length:4 atIndex:1];
    [k dispatchThreadgroups:(MSize){16, 1, 1} threadsPerThreadgroup:(MSize){64, 1, 1}];
    [k endEncoding];
}

static void copied(id<Cmd> c, id<Buf> from, id<Buf> to) {
    id<Blit> x = [c blitCommandEncoder];
    [x copyFromBuffer:from sourceOffset:0 toBuffer:to destinationOffset:0 size:4096];
    [x endEncoding];
}

static void events(uint32_t value) {
    id<Queue> other = [dev newCommandQueue];
    id<Event> event = [dev newSharedEvent];
    id<Buf> between = [dev newBufferWithLength:4096 options:32], back = [dev newBufferWithLength:4096 options:0];
    id<Cmd> late = [other commandBuffer];
    [late encodeWaitForEvent:event value:2];
    copied(late, between, back);
    [late commit];
    id<Cmd> behind = picture(other, value);
    waiting++;
    [behind commit];
    id<Cmd> early = [queue commandBuffer];
    [early encodeWaitForEvent:event value:1];
    filled(early, between, value);
    [early encodeSignalEvent:event value:2];
    [early commit];
    if ([late status] >= 4 || [early status] >= 4) {
        printf("  a command buffer did not wait for its event\n");
        wrong++;
    }
    event.signaledValue = 1;
    [late waitUntilCompleted];
    [behind waitUntilCompleted];
    const uint32_t *words = [back contents];
    if (!blind && (words[0] != value || words[1023] != value)) {
        printf("  after an event: %08x, not %08x\n", words[0], value);
        wrong++;
    }
}

static void again_from_the_handler(int left) {
    if (!left) {
        waiting--;
        return;
    }
    @autoreleasepool {
        id<Buf> b = [dev newBufferWithLength:4096 options:0];
        id<Cmd> c = [queue commandBuffer];
        filled(c, b, 77 + left);
        [c addCompletedHandler:^(id<Cmd> done) {
            const uint32_t *words = [b contents];
            wrong += !blind && (words[0] != 77 + left || words[1023] != 77 + left);
            again_from_the_handler(left - 1);
        }];
        [c commit];
    }
}

static void changed_later(void) {
    id<Buf> color = [dev newBufferWithLength:sizeof(Color) options:0];
    id<Tex> looked_at = small((Color){1, 0, 0, 1});
    id<Buf> back = [dev newBufferWithLength:SIDE * SIDE * 4 options:0];
    id<Tex> onto = texture(70, SIDE, SIDE, 5, 2, NO);
    id<Cmd> c = [queue commandBuffer];
    id<Render> e = [c renderCommandEncoderWithDescriptor:pass(onto, 0, 0, 0, 0)];
    Place left = {-1, -1, 1, 2}, right = {0, -1, 1, 2};
    Color none = {0, 0, 0, 0}, blue = {0, 0, 1, 1};
    [e setRenderPipelineState:plain];
    [e setVertexBytes:&left length:sizeof left atIndex:1];
    [e setFragmentBuffer:color offset:0 atIndex:0];
    for (int i = 0; i < 100; i++)
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e setRenderPipelineState:looked];
    [e setVertexBytes:&right length:sizeof right atIndex:1];
    [e setFragmentTexture:looked_at atIndex:0];
    [e setFragmentBytes:&none length:sizeof none atIndex:0];
    for (int i = 0; i < 100; i++)
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e endEncoding];
    copy_out(c, onto, back);
    usleep(2000);
    memcpy([color contents], &blue, sizeof blue);
    uint32_t green[16];
    for (int i = 0; i < 16; i++)
        green[i] = 0xff00ff00;
    [looked_at replaceRegion:(MRegion) { {0, 0, 0}, {4, 4, 1} }
                 mipmapLevel:0
                       slice:0
                   withBytes:green
                 bytesPerRow:16
               bytesPerImage:64];
    [c commit];
    [c waitUntilCompleted];
    const uint32_t *dots = [back contents];
    if (!blind && (dots[0] != 0xffff0000 || dots[SIDE - 1] != 0xff00ff00)) {
        printf("  changed after the draws: %08x %08x\n", dots[0], dots[SIDE - 1]);
        wrong++;
    }
}

static CAMetalLayer *layer;
static NSWindow *window;

static void open_window(void) {
    window = [[NSWindow alloc] initWithContentRect:(NSRect){50, 50, 400, 300}
                                         styleMask:15
                                           backing:2
                                             defer:NO];
    [window setReleasedWhenClosed:NO];
    NSView *view = [[NSView alloc] initWithFrame:(NSRect){0, 0, 400, 300}];
    layer = [CAMetalLayer new];
    layer.device = dev;
    layer.pixelFormat = 80;
    layer.displaySyncEnabled = NO;
    layer.drawableSize = (NSSize){400, 300};
    [view setLayer:layer];
    [view setWantsLayer:YES];
    [window setContentView:view];
    [window makeKeyAndOrderFront:nil];
}

static int draw_on_the_window(int number, uint32_t *seed) {
    id<Draw> d = [layer nextDrawable];
    if (!d || number % 13 == 5)
        return 0;
    id<Tex> depth = texture(252, [[d texture] width], [[d texture] height], 4, 2, NO);
    MTLRenderPassDescriptor *p = pass([d texture], 0, 0, 0, 1);
    p.depthAttachment.texture = depth;
    p.depthAttachment.loadAction = 2;
    p.depthAttachment.clearDepth = 1;
    MTLRenderPipelineDescriptor *kind = about(next(seed) & 1 ? @"looked" : @"plain");
    kind.colorAttachments[0].pixelFormat = 80;
    kind.colorAttachments[0].blendingEnabled = YES;
    kind.colorAttachments[0].destinationRGBBlendFactor = next(seed) % 10;
    kind.depthAttachmentPixelFormat = 252;
    id pipeline = pipe_(kind);
    id<Cmd> c = [queue commandBuffer];
    id<Render> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:pipeline];
    for (int i = 0; i < 150; i++) {
        Color color = color_of(number, i);
        Place place = {i % 15 / 7.5f - 1, i / 15 / 5.f - 1, 1 / 7.5f, .2f};
        [e setVertexBytes:&place length:sizeof place atIndex:1];
        [e setFragmentTexture:small(color) atIndex:0];
        [e setFragmentBytes:&color length:sizeof color atIndex:0];
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    }
    [e endEncoding];
    if (number % 5 == 3) {
        [c commit];
        [d present];
    } else {
        [c presentDrawable:d];
        [c commit];
    }
    return 1;
}

static void windows(void) {
    NSApplication *app = [NSApplication sharedApplication];
    [app setActivationPolicy:0];
    [app finishLaunching];
    uint32_t seed = 11;
    int shown = 0, opened = 0;
    for (int number = 0; CACurrentMediaTime() < end; number++)
        @autoreleasepool {
            if (number % 60 == 0) {
                [window close];
                window = nil;
                layer = nil;
                open_window();
                opened++;
            }
            if (number % 7 == 3)
                layer.drawableSize = (NSSize){100 + next(&seed) % 500, 100 + next(&seed) % 400};
            if (number % 20 == 11)
                [window setContentSize:(NSSize){200 + next(&seed) % 300, 200 + next(&seed) % 200}];
            id event;
            while ((event = [app nextEventMatchingMask:~0ul
                                             untilDate:nil
                                                inMode:NSDefaultRunLoopMode
                                               dequeue:YES]))
                [app sendEvent:event];
            shown += draw_on_the_window(number, &seed);
        }
    printf("%d pictures in %d windows\n", shown, opened);
    OK(shown > 60 && opened > 1);
}

int main(int count, char **words) {
    double seconds = count > 1 ? atoi(words[1]) : 8;
    int leave_after = count > 2 ? atoi(words[2]) : 0;
    blind = getenv("BLIND") != 0;
    @autoreleasepool {
        dev = MTLCreateSystemDefaultDevice();
        if (!dev) {
            printf("no device\n");
            exit(2);
        }
        queue = [dev newCommandQueue];
        NSError *error = nil;
        source = [dev newLibraryWithSource:[NSString stringWithUTF8String:TEXT] options:nil error:&error];
        if (!source) {
            printf("%s\n", [[error localizedDescription] UTF8String]);
            exit(2);
        }
        plain = pipe_(about(@"plain"));
        looked = pipe_(about(@"looked"));
        fill = [dev newComputePipelineStateWithFunction:[source newFunctionWithName:@"fill"] error:&error];
        step = [dev newComputePipelineStateWithFunction:[source newFunctionWithName:@"step"] error:&error];
        OK(fill && step);
    }
    end = CACurrentMediaTime() + seconds;
    pthread_t threads[PAINTERS + 1];
    for (long i = 0; i < PAINTERS; i++)
        pthread_create(&threads[i], 0, painter, (void *)i);
    pthread_create(&threads[PAINTERS], 0, noise, 0);
    if (leave_after) {
        usleep(leave_after * 1000);
        exit(7);
    }
    if (getenv("WINDOWS"))
        windows();
    uint32_t seed = 3;
    while (CACurrentMediaTime() < end && wrong < 10)
        @autoreleasepool {
            changed_later();
            chain(7);
            chain(5);
            many_wait(next(&seed));
            events(next(&seed));
            waiting++;
            again_from_the_handler(5);
        }
    stop = 1;
    for (int i = 0; i <= PAINTERS; i++)
        pthread_join(threads[i], 0);
    for (int i = 0; i < 5000 && waiting; i++)
        usleep(1000);
    OK(!waiting);
    printf("%d pictures and %d chains checked, %d dropped, %d wrong\n", checked, chained, dropped, wrong);
    OK(!wrong && checked > 20 && (chained > 1 || getenv("WINDOWS")));
    return bad;
}
