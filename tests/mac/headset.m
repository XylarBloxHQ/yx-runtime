#include "metal.h"

int rename(const char *, const char *);
int open(const char *, int, ...);
int close(int);
long write(int, const void *, unsigned long);
unsigned long strlen(const char *);
int strcmp(const char *, const char *);

@interface NSArray (Making)
+ (instancetype)arrayWithObjects:(const id *)o count:(NSUInteger)n;
@end

@interface NSWindow : NSObject
- (instancetype)initWithContentRect:(NSRect)r
                          styleMask:(NSUInteger)m
                            backing:(NSUInteger)b
                              defer:(BOOL)d;
- (void)makeKeyAndOrderFront:(id)s;
- (void)setContentView:(id)v;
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
@property BOOL framebufferOnly, displaySyncEnabled;
@property NSSize drawableSize;
- (id<Draw>)nextDrawable;
@end

@interface GCControllerButtonInput : NSObject
- (float)value;
- (BOOL)isPressed;
- (void)setValueChangedHandler:(void (^)(GCControllerButtonInput *, float, BOOL))b;
@end

@interface GCControllerAxisInput : NSObject
- (float)value;
@end

@interface GCControllerDirectionPad : NSObject
- (GCControllerAxisInput *)xAxis;
- (GCControllerAxisInput *)yAxis;
@end

@interface GCExtendedGamepad : NSObject
- (GCControllerButtonInput *)buttonA;
- (GCControllerButtonInput *)buttonB;
- (GCControllerButtonInput *)leftShoulder;
- (GCControllerButtonInput *)rightTrigger;
- (GCControllerDirectionPad *)leftThumbstick;
- (GCControllerDirectionPad *)rightThumbstick;
@end

@interface Haptics : NSObject
- (Haptics *)createEngineWithLocality:(NSString *)l;
- (BOOL)startAndReturnError:(id *)e;
- (Haptics *)createPlayerWithPattern:(id)p error:(id *)e;
- (BOOL)startAtTime:(double)t error:(id *)e;
- (BOOL)stopAtTime:(double)t error:(id *)e;
@end

@interface GCController : NSObject
+ (NSArray *)controllers;
- (GCExtendedGamepad *)extendedGamepad;
- (NSString *)vendorName;
- (Haptics *)haptics;
@end

@interface CHHapticEventParameter : NSObject
- (id)initWithParameterID:(NSString *)i value:(float)v;
@end

@interface CHHapticEvent : NSObject
- (id)initWithEventType:(NSString *)t
             parameters:(NSArray *)p
           relativeTime:(double)r
               duration:(double)d;
@end

@interface CHHapticPattern : NSObject
- (id)initWithEvents:(NSArray *)e parameters:(NSArray *)p error:(id *)x;
@end

extern NSString *const NSDefaultRunLoopMode;
extern NSString *const GCHapticsLocalityLeftHandle;
extern NSString *const CHHapticEventTypeHapticContinuous;
extern NSString *const CHHapticEventParameterIDHapticIntensity;
extern float GCHapticDurationInfinite;

static NSApplication *app;
static CAMetalLayer *layer;
static id quarters, sampler;
static id<Tex> colors;
static id<Buf> corners;
static int pictures, news;

#define RIGHT_A "/user/hand/right/input/a/click 1\n"
#define LEFT_STICK "/user/hand/left/input/thumbstick 0.5 -0.75\n"
#define RIGHT_STICK_AT_REST "/user/hand/right/input/thumbstick 0.05 -0.05\n"
#define RIGHT_TRIGGER "/user/hand/right/input/trigger/value 0.6\n"
#define LEFT_GRIP "/user/hand/left/input/squeeze/value 0.9\n"
#define BOTH_STICKS \
    "/user/hand/left/input/thumbstick/click 1\n/user/hand/right/input/thumbstick/click 1\n"

static void frame(void) {
    @autoreleasepool {
        id e;
        while ((e = [app nextEventMatchingMask:~0ul
                                     untilDate:nil
                                        inMode:NSDefaultRunLoopMode
                                       dequeue:YES]))
            [app sendEvent:e];
        id<Draw> drawable = [layer nextDrawable];
        if (!drawable)
            return;
        id<Cmd> commands = [queue commandBuffer];
        id<Render> encoder =
            [commands renderCommandEncoderWithDescriptor:pass([drawable texture], 0, 0, 0, 1)];
        Uni whole = {{0, 0, 0, 0}, 1, 1};
        [encoder setVertexBuffer:corners offset:0 atIndex:16];
        [encoder setRenderPipelineState:quarters];
        [encoder setVertexBytes:&whole length:sizeof whole atIndex:1];
        [encoder setFragmentTexture:colors atIndex:0];
        [encoder setFragmentSamplerState:sampler atIndex:0];
        [encoder drawPrimitives:4 vertexStart:0 vertexCount:4];
        [encoder endEncoding];
        [commands presentDrawable:drawable];
        [commands commit];
        pictures++;
    }
}

static void draw_for(double seconds) {
    double end = CACurrentMediaTime() + seconds;
    while (CACurrentMediaTime() < end)
        frame();
}

static void give_orders(const char *orders) {
    char file[600];
    snprintf(file, sizeof file, "%s.new", getenv("HEADSET_ORDERS"));
    int to = open(file, 0x601, 0600);
    OK(write(to, orders, strlen(orders)) == (long)strlen(orders));
    close(to);
    OK(!rename(file, getenv("HEADSET_ORDERS")));
}

static void mark(const char *step) {
    char command[900];
    snprintf(command, sizeof command, "echo '== %s' >> \"$HEADSET_NOTES\"", step);
    OK(!system(command));
}

static int noted(const char *line) {
    char command[900];
    snprintf(command, sizeof command,
             "awk -v line='%s' '/^==/ { found = 0 } $0 == line { found = 1 } END { exit !found }' "
             "\"$HEADSET_NOTES\"",
             line);
    return !system(command);
}

static void wait_for_note(int line, const char *text) {
    for (int i = 0; i < 60; i++) {
        if (noted(text))
            return;
        draw_for(.05);
    }
    bad++;
    printf("FAIL line %d: the headset never saw \"%s\"\n", line, text);
}

#define WAIT(text) wait_for_note(__LINE__, text)
#define UNTIL(condition)                                   \
    do {                                                   \
        double end = CACurrentMediaTime() + 3;             \
        while (!(condition) && CACurrentMediaTime() < end) \
            frame();                                       \
        OK(condition);                                     \
    } while (0)

static GCController *worn(void) {
    NSArray *all = [GCController controllers];
    return [all count] ? all[0] : nil;
}

static float x_of(GCControllerDirectionPad *stick) {
    return [[stick xAxis] value];
}

static float y_of(GCControllerDirectionPad *stick) {
    return [[stick yAxis] value];
}

static void use_the_controllers(void) {
    mark("controllers");
    give_orders("controllers 1\n");
    UNTIL(worn() != nil);
    GCController *controller = worn();
    OK(controller && !strcmp([[controller vendorName] UTF8String], "VR controllers"));
    GCExtendedGamepad *pad = [controller extendedGamepad];
    OK(pad && ![[pad buttonA] isPressed]);
    [[pad buttonA]
        setValueChangedHandler:^(GCControllerButtonInput *b, float v, BOOL p) { news++; }];
    give_orders("controllers 1\n" RIGHT_A LEFT_STICK RIGHT_STICK_AT_REST RIGHT_TRIGGER LEFT_GRIP);
    UNTIL([[pad buttonA] isPressed]);
    draw_for(.05);
    OK(x_of([pad leftThumbstick]) == .5f && y_of([pad leftThumbstick]) == -.75f);
    OK(x_of([pad rightThumbstick]) == 0 && y_of([pad rightThumbstick]) == 0);
    OK([[pad rightTrigger] value] == .6f && [[pad leftShoulder] isPressed]);
    OK(![[pad buttonB] isPressed]);
    give_orders("controllers 1\n");
    UNTIL(![[pad buttonA] isPressed]);
    UNTIL(news == 2);
    OK(x_of([pad leftThumbstick]) == 0);

    Haptics *engine = [[controller haptics] createEngineWithLocality:GCHapticsLocalityLeftHandle];
    OK([engine startAndReturnError:0]);
    id strength =
        [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticIntensity
                                                      value:.8f];
    id event = [[CHHapticEvent alloc] initWithEventType:CHHapticEventTypeHapticContinuous
                                             parameters:[NSArray arrayWithObjects:&strength count:1]
                                           relativeTime:0
                                               duration:GCHapticDurationInfinite];
    id pattern = [[CHHapticPattern alloc] initWithEvents:[NSArray arrayWithObjects:&event count:1]
                                              parameters:nil
                                                   error:0];
    Haptics *player = [engine createPlayerWithPattern:pattern error:0];
    OK([player startAtTime:0 error:0]);
    WAIT("shake /user/hand/left/output/haptic 0.80");
    OK([player stopAtTime:0 error:0]);
    WAIT("still /user/hand/left/output/haptic");
}

int main(void) {
    @autoreleasepool {
        app = [NSApplication sharedApplication];
        [app setActivationPolicy:0];
        [app finishLaunching];
        start();
        NSWindow *window = [[NSWindow alloc] initWithContentRect:(NSRect){100, 100, 640, 480}
                                                       styleMask:15
                                                         backing:2
                                                           defer:NO];
        NSView *view = [[NSView alloc] initWithFrame:(NSRect){0, 0, 640, 480}];
        layer = [CAMetalLayer new];
        layer.device = dev;
        layer.drawableSize = (NSSize){640, 480};
        layer.displaySyncEnabled = NO;
        [view setLayer:layer];
        [view setWantsLayer:YES];
        [window setContentView:view];
        [window makeKeyAndOrderFront:nil];
        quarters = pipe_(pdesc(@"ftex", 80));
        sampler = [dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]];
        Vtx whole[] = {{-1, 1, {0}}, {-1, -1, {0}}, {1, 1, {0}}, {1, -1, {0}}};
        corners = [dev newBufferWithBytes:whole length:sizeof whole options:0];
        uint8_t four[] = {255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255};
        colors = texture(70, 2, 2, 1, 1, NO);
        [colors replaceRegion:(MRegion) { {0, 0, 0}, {2, 2, 1} }
                  mipmapLevel:0
                        slice:0
                    withBytes:four
                  bytesPerRow:8
                bytesPerImage:16];

        if (getenv("HEADSET_MISSING")) {
            draw_for(.5);
            OK(pictures > 20 && worn() == nil);
            _exit(bad != 0);
        }

        WAIT("picture 640x480 red green blue white");
        OK(worn() == nil);
        use_the_controllers();

        mark("another size");
        layer.drawableSize = (NSSize){800, 450};
        WAIT("picture 800x450 red green blue white");
        NSRect whole_window = [view bounds];
        layer.drawableSize = (NSSize){whole_window.w, whole_window.h};
        draw_for(.6);

        mark("another room");
        give_orders("controllers 1\nhead 1.5708\nrooms 1\n");
        WAIT("screen at -2.25 0.50 0.00 turned 1.57 size 3.20 1.80");
        mark("both sticks");
        give_orders("controllers 1\nhead 0\nrooms 1\n" BOTH_STICKS);
        draw_for(.5);
        OK(!noted("screen at 0.25 0.50 -2.50 turned 0.00 size 3.20 1.80"));
        WAIT("screen at 0.25 0.50 -2.50 turned 0.00 size 3.20 1.80");

        mark("pause");
        give_orders("rooms 1\npause 1\n");
        WAIT("state stopping");
        int before = pictures;
        draw_for(.3);
        OK(pictures > before + 10);
        mark("back");
        give_orders("rooms 1\ncontrollers 1\n");
        WAIT("state focused");
        UNTIL(worn() != nil);

        mark("lost");
        give_orders("rooms 1\ncontrollers 1\nlost 1\n");
        UNTIL(worn() == nil);
        WAIT("session closed");
        before = pictures;
        draw_for(.3);
        OK(pictures > before + 10);
    }
    printf(bad ? "headset: %d problems\n" : "headset ok\n", bad);
    _exit(bad ? 1 : 0);
}
