#include "metal.h"
#include "far.h"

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
@property BOOL displaySyncEnabled;
@property NSSize drawableSize;
- (id<Draw>)nextDrawable;
@end

ssize_t send(int, const void *, size_t, int);
ssize_t recv(int, void *, size_t, int);

extern NSString *const NSDefaultRunLoopMode;
static NSApplication *app;
static CAMetalLayer *layer;
static int port, tied;
static _Atomic int playing;

static void *play(void *nothing) {
    int s = socket(2, 2, 17);
    struct addr server = at(port), from;
    u8 packet[40] = {0x85, 1, 2, 3}, answer[1200];
    u32 size = 16;
    if (tied)
        connect(s, &server, 16);
    while (playing) {
        if (tied) {
            send(s, packet, sizeof packet, 0);
            recv(s, answer, sizeof answer, 0);
        } else {
            sendto(s, packet, sizeof packet, 0, &server, 16);
            recvfrom(s, answer, sizeof answer, 0, &from, &size);
        }
        usleep(50000);
    }
    close(s);
    return 0;
}

static int picture(void) {
    id<Draw> d = [layer nextDrawable];
    if (!d)
        return 0;
    id<Cmd> c = [queue commandBuffer];
    [[c renderCommandEncoderWithDescriptor:pass([d texture], .1, .1, .2, 1)] endEncoding];
    [c presentDrawable:d];
    [c commit];
    return 1;
}

static double pictures_a_second(double seconds) {
    int count = 0;
    double start = CACurrentMediaTime(), end = start + seconds;
    while (CACurrentMediaTime() < end)
        @autoreleasepool {
            id e;
            while ((e = [app nextEventMatchingMask:~0ul
                                         untilDate:nil
                                            inMode:NSDefaultRunLoopMode
                                           dequeue:YES]))
                [app sendEvent:e];
            count += picture();
        }
    return count / (CACurrentMediaTime() - start);
}

int main(int c, char **v) {
    @autoreleasepool {
        port = atoi(v[1]);
        tied = atoi(v[2]);
        app = [NSApplication sharedApplication];
        [app setActivationPolicy:0];
        [app finishLaunching];
        start();
        NSRect frame = {0, 0, 320, 240};
        NSWindow *window = [[NSWindow alloc] initWithContentRect:frame
                                                       styleMask:15
                                                         backing:2
                                                           defer:NO];
        NSView *view = [[NSView alloc] initWithFrame:frame];
        layer = [CAMetalLayer new];
        layer.device = dev;
        layer.displaySyncEnabled = NO;
        layer.drawableSize = (NSSize){320, 240};
        [view setLayer:layer];
        [view setWantsLayer:YES];
        [window setContentView:view];
        [window makeKeyAndOrderFront:nil];
        pictures_a_second(1);

        double menu = pictures_a_second(1);
        pthread_t thread;
        playing = 1;
        pthread_create(&thread, 0, play, 0);
        pictures_a_second(.6);
        double game = pictures_a_second(1);
        playing = 0;
        pictures_a_second(4);
        double silence = pictures_a_second(1);
        pictures_a_second(6);
        double after = pictures_a_second(1);

        printf("menu %.0f, game %.0f, no packets %.0f, menu again %.0f\n", menu, game, silence,
               after);
        OK(menu > 300 && menu < 420);
        OK(game > 600);
        OK(silence > 600);
        OK(after > 300 && after < 420);
        printf("menus done, %d bad\n", bad);
        return bad;
    }
}
