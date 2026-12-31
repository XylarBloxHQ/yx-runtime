#include "metal.h"

@interface NSWindow : NSObject
- (instancetype)initWithContentRect:(NSRect)r
                          styleMask:(NSUInteger)m
                            backing:(NSUInteger)b
                              defer:(BOOL)d;
- (void)makeKeyAndOrderFront:(id)s;
- (void)setContentView:(id)v;
- (CGFloat)backingScaleFactor;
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
@property NSUInteger pixelFormat;
@property NSSize drawableSize;
- (id<Draw>)nextDrawable;
@end

extern NSString *const NSDefaultRunLoopMode;
static NSWindow *window;
static CAMetalLayer *layer;
static id board;

static const char TEXT[] =
    "#include <metal_stdlib>\n"
    "using namespace metal;\n"
    "vertex float4 all(uint i [[vertex_id]]) {\n"
    "    return float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0, 1);\n"
    "}\n"
    "fragment float4 board(float4 at [[position]], constant float2 &size [[buffer(0)]]) {\n"
    "    float2 part = at.xy / size;\n"
    "    float2 edge = min(at.xy, size - at.xy);\n"
    "    if (min(edge.x, edge.y) < 4.0)\n"
    "        return float4(0, 1, 0, 1);\n"
    "    return part.x < 0.5 ? float4(1, 0, 0, 1) : float4(0, 0, 1, 1);\n"
    "}\n";

static NSSize fit(NSView *view) {
    float factor = [window backingScaleFactor];
    NSRect all = [view bounds];
    return (NSSize){(int)(all.w * factor), (int)(all.h * factor)};
}

@interface Screen : NSView
@end

@implementation Screen
- (void)viewDidChangeBackingProperties {
    if (layer) {
        layer.drawableSize = fit(self);
        printf("draws %.0f x %.0f\n", layer.drawableSize.w, layer.drawableSize.h);
        fflush(0);
    }
}
@end

static void frame(void) {
    id<Draw> drawable = [layer nextDrawable];
    if (!drawable)
        return;
    id<Cmd> command = [queue commandBuffer];
    id<Render> encoder = [command renderCommandEncoderWithDescriptor:pass([drawable texture], 0, 0, 0, 1)];
    float size[2] = {layer.drawableSize.w, layer.drawableSize.h};
    [encoder setRenderPipelineState:board];
    [encoder setFragmentBytes:size length:sizeof size atIndex:0];
    [encoder drawPrimitives:3 vertexStart:0 vertexCount:3];
    [encoder endEncoding];
    [command presentDrawable:drawable];
    [command commit];
}

int main(int count, char **words) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:0];
        [app finishLaunching];
        dev = MTLCreateSystemDefaultDevice();
        queue = [dev newCommandQueue];
        NSError *error = nil;
        id<Lib> source = [dev newLibraryWithSource:[NSString stringWithUTF8String:TEXT]
                                           options:nil
                                             error:&error];
        MTLRenderPipelineDescriptor *both = [MTLRenderPipelineDescriptor new];
        both.vertexFunction = [source newFunctionWithName:@"all"];
        both.fragmentFunction = [source newFunctionWithName:@"board"];
        both.colorAttachments[0].pixelFormat = 80;
        board = pipe_(both);
        window = [[NSWindow alloc] initWithContentRect:(NSRect){100, 100, 901, 603}
                                             styleMask:15
                                               backing:2
                                                 defer:NO];
        Screen *view = [[Screen alloc] initWithFrame:(NSRect){0, 0, 901, 603}];
        layer = [CAMetalLayer new];
        layer.device = dev;
        [view setLayer:layer];
        [view setWantsLayer:YES];
        [window setContentView:view];
        [window makeKeyAndOrderFront:nil];
        [view viewDidChangeBackingProperties];
        for (double end = CACurrentMediaTime() + atoi(words[1]); CACurrentMediaTime() < end;)
            @autoreleasepool {
                id event;
                while ((event = [app nextEventMatchingMask:~0ul
                                                 untilDate:nil
                                                    inMode:NSDefaultRunLoopMode
                                                   dequeue:YES]))
                    [app sendEvent:event];
                frame();
                usleep(4000);
            }
    }
    return 0;
}
